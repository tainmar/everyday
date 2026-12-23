use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use laravel::config::Section;
use laravel::container::singleton;
use laravel::http::client::Client;
use laravel::model::update;
use laravel::task;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::services::Apns;
use crate::models::AccessToken;

/// APNs accepts a provider token for up to an hour and rejects refreshing it more than every 20 minutes.
const TOKEN_LIFETIME: Duration = Duration::from_secs(50 * 60);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

/// One notification for one device. Without an alert it is a silent background push: the app
/// wakes, cancels today's reminder if someone else already took the photo, and syncs.
#[derive(Clone, Debug)]
pub struct Delivery {
    pub access_token_id: u64,
    pub user_id: u64,
    pub device_token: String,
    pub sandbox: bool,
    pub alert: Option<Alert>,
    pub thread: String,
    pub data: Value,
}

pub struct Push {
    apns: Option<Arc<ApnsClient>>,
    recorded: Option<Mutex<Vec<Delivery>>>,
}

#[singleton]
async fn push(config: Section<Apns>) -> laravel::Result<Push> {
    Ok(Push {
        apns: ApnsClient::from_config(&config).map(Arc::new),
        recorded: None,
    })
}

impl Push {
    /// Records deliveries instead of sending them.
    pub fn fake() -> Self {
        Push {
            apns: None,
            recorded: Some(Mutex::new(Vec::new())),
        }
    }

    pub fn sent(&self) -> Vec<Delivery> {
        self.recorded
            .as_ref()
            .map(|recorded| recorded.lock().expect("recorded pushes poisoned").clone())
            .unwrap_or_default()
    }

    /// Sends in the background so an upload never waits on Apple. Unconfigured push is a no-op.
    pub fn send(&self, deliveries: Vec<Delivery>) -> laravel::Result<()> {
        if let Some(recorded) = &self.recorded {
            recorded.lock().expect("recorded pushes poisoned").extend(deliveries);
            return Ok(());
        }
        let Some(apns) = self.apns.clone() else {
            return Ok(());
        };
        if deliveries.is_empty() {
            return Ok(());
        }
        task::background(async move {
            for delivery in deliveries {
                if let Err(error) = apns.deliver(&delivery).await {
                    tracing::error!(%error, access_token_id = delivery.access_token_id, "push delivery failed");
                }
            }
            Ok(())
        })
    }
}

struct ApnsClient {
    client: Client,
    key: EncodingKey,
    key_id: String,
    team_id: String,
    topic: String,
    provider_token: Mutex<Option<(String, Instant)>>,
}

impl ApnsClient {
    fn from_config(config: &Apns) -> Option<ApnsClient> {
        let (Some(key_id), Some(team_id), Some(pem), Some(topic)) =
            (&config.key_id, &config.team_id, &config.private_key, &config.topic)
        else {
            return None;
        };
        let key = match EncodingKey::from_ec_pem(pem.replace("\\n", "\n").as_bytes()) {
            Ok(key) => key,
            Err(error) => {
                tracing::error!(%error, "APNS_PRIVATE_KEY is not a valid .p8 key; push is disabled");
                return None;
            }
        };
        Some(ApnsClient {
            client: Client::new(),
            key,
            key_id: key_id.clone(),
            team_id: team_id.clone(),
            topic: topic.clone(),
            provider_token: Mutex::new(None),
        })
    }

    fn provider_token(&self) -> laravel::Result<String> {
        let mut cached = self.provider_token.lock().expect("provider token poisoned");
        if let Some((token, issued)) = cached.as_ref()
            && issued.elapsed() < TOKEN_LIFETIME
        {
            return Ok(token.clone());
        }
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        let claims = json!({ "iss": self.team_id, "iat": laravel::now().timestamp().as_second() });
        let token = encode(&header, &claims, &self.key).map_err(|error| laravel::Error::msg(error.to_string()))?;
        *cached = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    async fn deliver(&self, delivery: &Delivery) -> laravel::Result<()> {
        let host = if delivery.sandbox {
            "https://api.sandbox.push.apple.com"
        } else {
            "https://api.push.apple.com"
        };
        let mut aps = json!({ "content-available": 1, "thread-id": delivery.thread });
        if let Some(alert) = &delivery.alert {
            aps["alert"] = json!(alert);
            aps["sound"] = json!("default");
        }
        let mut payload = delivery.data.clone();
        payload["aps"] = aps;

        let (push_type, priority) = if delivery.alert.is_some() {
            ("alert", "10")
        } else {
            ("background", "5")
        };
        let response = self
            .client
            .post(format!("{host}/3/device/{}", delivery.device_token))
            .token(self.provider_token()?)
            .headers([
                ("apns-topic", self.topic.as_str()),
                ("apns-push-type", push_type),
                ("apns-priority", priority),
            ])
            .json(payload)
            .await?;

        let status = response.status().as_u16();
        if status == 200 {
            return Ok(());
        }
        let reason = response
            .json::<Value>()
            .ok()
            .and_then(|body| body["reason"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let apns_id = response
            .headers()
            .get("apns-id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();

        // A device that uninstalled the app, or a token from the other environment, never comes back...
        if matches!(
            reason.as_str(),
            "Unregistered" | "BadDeviceToken" | "DeviceTokenNotForTopic"
        ) {
            tracing::info!(
                status,
                reason,
                apns_id,
                access_token_id = delivery.access_token_id,
                "push token retired"
            );
            if let Some(mut token) = AccessToken::find(delivery.access_token_id).await? {
                update!(token {
                    apns_token: None::<String>
                })
                .await?;
            }
            return Ok(());
        }
        // Apple refused our own credentials: the next send must sign a fresh provider token...
        if reason == "ExpiredProviderToken" || reason == "InvalidProviderToken" {
            *self.provider_token.lock().expect("provider token poisoned") = None;
        }
        // Everything else means pushes are not arriving (bad key, wrong topic, throttled, Apple down)...
        tracing::error!(
            status,
            reason,
            apns_id,
            access_token_id = delivery.access_token_id,
            user_id = delivery.user_id,
            "APNs rejected a push"
        );
        Ok(())
    }
}
