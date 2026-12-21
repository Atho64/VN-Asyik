//! Anki integration: loopback-only `AnkiConnect` v6 client on desktop, and
//! `AnkiDroid` Share Intent capability reporting on Android.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::CommandError;

const MAX_ANKI_URL: usize = 160;

/// User-configurable Anki export settings (persisted inside `Settings` JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnkiSettings {
    pub url: String,
    pub deck: String,
    pub model: String,
    pub field_expression: String,
    pub field_reading: String,
    pub field_meaning: String,
    pub field_sentence: String,
    pub field_translation: String,
    pub field_explanation: String,
}

impl Default for AnkiSettings {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:8765".to_owned(),
            deck: "VN Asyik".to_owned(),
            model: "Basic".to_owned(),
            field_expression: "Expression".to_owned(),
            field_reading: "Reading".to_owned(),
            field_meaning: "Meaning".to_owned(),
            field_sentence: "Sentence".to_owned(),
            field_translation: "Translation".to_owned(),
            field_explanation: "Explanation".to_owned(),
        }
    }
}

impl AnkiSettings {
    /// Normalize and validate the loopback URL and non-empty fields.
    ///
    /// # Errors
    /// Returns [`AnkiError::InvalidUrl`] when the URL is not loopback HTTP.
    pub fn validated(mut self) -> Result<Self, AnkiError> {
        self.url = normalize_anki_url(&self.url)?;
        self.deck = self.deck.trim().to_owned();
        if self.deck.is_empty() {
            "VN Asyik".clone_into(&mut self.deck);
        }
        self.model = self.model.trim().to_owned();
        if self.model.is_empty() {
            "Basic".clone_into(&mut self.model);
        }
        self.field_expression = self.field_expression.trim().to_owned();
        self.field_reading = self.field_reading.trim().to_owned();
        self.field_meaning = self.field_meaning.trim().to_owned();
        self.field_sentence = self.field_sentence.trim().to_owned();
        self.field_translation = self.field_translation.trim().to_owned();
        self.field_explanation = self.field_explanation.trim().to_owned();
        Ok(self)
    }
}

/// Payload for adding one vocabulary card from a clicked overlay word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiCardInput {
    pub expression: String,
    #[serde(default)]
    pub reading: String,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub sentence: String,
    #[serde(default)]
    pub translation: String,
    #[serde(default)]
    pub explanation: String,
}

/// Anki availability and deck/model discovery snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiStatus {
    pub available: bool,
    pub version: Option<u32>,
    pub decks: Vec<String>,
    pub models: Vec<String>,
    pub android_intent_only: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnkiError {
    #[error("AnkiConnect URL must be http://127.0.0.1 or http://localhost")]
    InvalidUrl,
    #[error("could not reach AnkiConnect: open Anki Desktop with add-on 2055492159 installed")]
    Unreachable,
    #[error("AnkiConnect returned an error: {0}")]
    Api(String),
    #[error("this card already exists in the selected Anki deck")]
    Duplicate,
    #[error("Anki card expression cannot be empty")]
    EmptyExpression,
    #[error("Anki integration is not available on this platform")]
    Unsupported,
}

impl AnkiError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidUrl => "screen_translate_anki_url_invalid",
            Self::Unreachable => "screen_translate_anki_unreachable",
            Self::Api(_) => "screen_translate_anki_error",
            Self::Duplicate => "screen_translate_anki_duplicate",
            Self::EmptyExpression => "screen_translate_anki_empty",
            Self::Unsupported => "screen_translate_anki_unsupported",
        }
    }
}

impl From<AnkiError> for CommandError {
    fn from(err: AnkiError) -> Self {
        Self::new(err.code(), err.to_string())
    }
}

/// Validate that an `AnkiConnect` URL targets only loopback `http`.
///
/// # Errors
/// Returns [`AnkiError::InvalidUrl`] for remote hosts, HTTPS/other schemes, or credentials.
pub fn normalize_anki_url(raw: &str) -> Result<String, AnkiError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("http://127.0.0.1:8765".to_owned());
    }
    if trimmed.chars().count() > MAX_ANKI_URL || trimmed.chars().any(char::is_control) {
        return Err(AnkiError::InvalidUrl);
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| AnkiError::InvalidUrl)?;
    if parsed.scheme() != "http" {
        return Err(AnkiError::InvalidUrl);
    }
    let Some(host) = parsed.host_str() else {
        return Err(AnkiError::InvalidUrl);
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1") {
        return Err(AnkiError::InvalidUrl);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AnkiError::InvalidUrl);
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(AnkiError::InvalidUrl);
    }
    Ok(trimmed.to_owned())
}

async fn invoke_anki(
    client: &reqwest::Client,
    url: &str,
    action: &str,
    params: Value,
) -> Result<Value, AnkiError> {
    let body = json!({
        "action": action,
        "version": 6,
        "params": params,
    });
    let response = client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|_| AnkiError::Unreachable)?;
    if !response.status().is_success() {
        return Err(AnkiError::Api(format!("HTTP {}", response.status())));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|_| AnkiError::Api("Invalid JSON response".to_owned()))?;
    if let Some(err) = value.get("error").and_then(Value::as_str)
        && !err.trim().is_empty()
    {
        return Err(AnkiError::Api(err.to_owned()));
    }
    Ok(value.get("result").cloned().unwrap_or(Value::Null))
}

fn escape_anki_query(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Probe local `AnkiConnect` status, decks, and note models.
pub async fn desktop_status(client: &reqwest::Client, settings: &AnkiSettings) -> AnkiStatus {
    let url = match normalize_anki_url(&settings.url) {
        Ok(url) => url,
        Err(err) => {
            return AnkiStatus {
                available: false,
                version: None,
                decks: Vec::new(),
                models: Vec::new(),
                android_intent_only: false,
                error: Some(err.to_string()),
            };
        }
    };
    let version = match invoke_anki(client, &url, "version", json!({})).await {
        Ok(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()),
        Err(err) => {
            return AnkiStatus {
                available: false,
                version: None,
                decks: Vec::new(),
                models: Vec::new(),
                android_intent_only: false,
                error: Some(err.to_string()),
            };
        }
    };
    let decks = invoke_anki(client, &url, "deckNames", json!({}))
        .await
        .ok()
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default();
    let models = invoke_anki(client, &url, "modelNames", json!({}))
        .await
        .ok()
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default();
    AnkiStatus {
        available: true,
        version,
        decks,
        models,
        android_intent_only: false,
        error: None,
    }
}

fn build_note_fields(
    settings: &AnkiSettings,
    card: &AnkiCardInput,
    model_fields: &[String],
) -> (String, serde_json::Map<String, Value>) {
    let mut map = serde_json::Map::new();
    let mappings = [
        (&settings.field_expression, card.expression.trim()),
        (&settings.field_reading, card.reading.trim()),
        (&settings.field_meaning, card.meaning.trim()),
        (&settings.field_sentence, card.sentence.trim()),
        (&settings.field_translation, card.translation.trim()),
        (&settings.field_explanation, card.explanation.trim()),
    ];

    let has_model_info = !model_fields.is_empty();
    let mut matched_expression_field: Option<String> = None;

    for (field_name, value) in mappings {
        let field = field_name.trim();
        if field.is_empty() || value.is_empty() {
            continue;
        }
        if !has_model_info || model_fields.iter().any(|existing| existing == field) {
            if matched_expression_field.is_none() && field == settings.field_expression.trim() {
                matched_expression_field = Some(field.to_owned());
            }
            map.insert(field.to_owned(), Value::String(value.to_owned()));
        }
    }

    // Fallback for Anki's built-in Front/Back Basic note type when custom field names
    // do not exist on the chosen model.
    if map.is_empty()
        && model_fields.iter().any(|f| f == "Front")
        && model_fields.iter().any(|f| f == "Back")
    {
        let front =
            if card.reading.trim().is_empty() || card.reading.trim() == card.expression.trim() {
                card.expression.trim().to_owned()
            } else {
                format!("{} [{}]", card.expression.trim(), card.reading.trim())
            };
        let mut back_parts = Vec::new();
        if !card.meaning.trim().is_empty() {
            back_parts.push(card.meaning.trim().to_owned());
        }
        if !card.explanation.trim().is_empty() {
            back_parts.push(card.explanation.trim().to_owned());
        }
        if !card.sentence.trim().is_empty() {
            back_parts.push(card.sentence.trim().to_owned());
        }
        if !card.translation.trim().is_empty() {
            back_parts.push(card.translation.trim().to_owned());
        }
        map.insert("Front".to_owned(), Value::String(front));
        map.insert(
            "Back".to_owned(),
            Value::String(back_parts.join("<br><br>")),
        );
        return ("Front".to_owned(), map);
    }

    let dup_field = matched_expression_field.unwrap_or_else(|| {
        if settings.field_expression.trim().is_empty() {
            "Expression".to_owned()
        } else {
            settings.field_expression.trim().to_owned()
        }
    });
    (dup_field, map)
}

/// Add a note via `AnkiConnect` after checking for duplicates in the target deck.
///
/// # Errors
/// Returns [`AnkiError`] if the URL is non-loopback, `AnkiConnect` is unreachable,
/// a duplicate exists, or `AnkiConnect` rejects the request.
pub async fn desktop_add_note(
    client: &reqwest::Client,
    settings: &AnkiSettings,
    card: &AnkiCardInput,
) -> Result<i64, AnkiError> {
    let expr = card.expression.trim();
    if expr.is_empty() {
        return Err(AnkiError::EmptyExpression);
    }
    let validated = settings.clone().validated()?;
    let model_fields = invoke_anki(
        client,
        &validated.url,
        "modelFieldNames",
        json!({ "modelName": validated.model }),
    )
    .await
    .ok()
    .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
    .unwrap_or_default();

    let (dup_field, fields) = build_note_fields(&validated, card, &model_fields);
    if fields.is_empty() {
        return Err(AnkiError::Api(
            "No matching note fields found for the selected Anki model.".to_owned(),
        ));
    }

    let dup_value = fields
        .get(&dup_field)
        .and_then(Value::as_str)
        .unwrap_or(expr);
    let query = format!(
        "deck:\"{}\" \"{}:{}\"",
        escape_anki_query(&validated.deck),
        escape_anki_query(&dup_field),
        escape_anki_query(dup_value),
    );
    let existing = invoke_anki(
        client,
        &validated.url,
        "findNotes",
        json!({ "query": query }),
    )
    .await?;
    if existing.as_array().is_some_and(|arr| !arr.is_empty()) {
        return Err(AnkiError::Duplicate);
    }

    let _ = invoke_anki(
        client,
        &validated.url,
        "createDeck",
        json!({ "deck": validated.deck }),
    )
    .await;

    let note = json!({
        "deckName": validated.deck,
        "modelName": validated.model,
        "fields": Value::Object(fields),
        "options": {
            "allowDuplicate": false,
            "duplicateScope": "deck",
        },
        "tags": ["vn-asyik"],
    });
    let added = invoke_anki(client, &validated.url, "addNote", json!({ "note": note })).await?;
    added
        .as_i64()
        .ok_or_else(|| AnkiError::Api("AnkiConnect did not return a note ID".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_anki(responses: Vec<Value>) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = tokio::spawn(async move {
            let mut requests = Vec::new();
            for reply in responses {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0_u8; 65536];
                let mut raw = String::new();
                loop {
                    let read = socket.read(&mut buf).await.expect("read");
                    if read == 0 {
                        break;
                    }
                    raw.push_str(&String::from_utf8_lossy(&buf[..read]));
                    if let Some(hdr) = raw.find("\r\n\r\n") {
                        let len = raw[..hdr]
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length: ")
                                    .or_else(|| line.strip_prefix("Content-Length: "))
                            })
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if raw.len() >= hdr + 4 + len {
                            let body_str = &raw[hdr + 4..hdr + 4 + len];
                            if let Ok(json_req) = serde_json::from_str::<Value>(body_str) {
                                requests.push(json_req);
                            }
                            break;
                        }
                    }
                }
                let body = reply.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(resp.as_bytes()).await.expect("write");
                let _ = socket.shutdown().await;
            }
            requests
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[test]
    fn rejects_non_loopback_anki_urls() {
        assert_eq!(
            normalize_anki_url("http://example.com:8765"),
            Err(AnkiError::InvalidUrl)
        );
        assert_eq!(
            normalize_anki_url("https://127.0.0.1:8765"),
            Err(AnkiError::InvalidUrl)
        );
        assert_eq!(
            normalize_anki_url("http://localhost:8765/").unwrap(),
            "http://localhost:8765"
        );
        assert_eq!(normalize_anki_url("").unwrap(), "http://127.0.0.1:8765");
    }

    #[tokio::test]
    async fn adds_note_and_detects_duplicates() {
        let (url, handle) = mock_anki(vec![
            json!({"result": ["Expression", "Reading", "Meaning", "Sentence", "Translation", "Explanation"], "error": null}),
            json!({"result": [], "error": null}),
            json!({"result": 1, "error": null}),
            json!({"result": 1_700_000_001_i64, "error": null}),
        ])
        .await;
        let settings = AnkiSettings {
            url: url.clone(),
            ..AnkiSettings::default()
        };
        let card = AnkiCardInput {
            expression: "約束".into(),
            reading: "やくそく".into(),
            meaning: "Janji".into(),
            sentence: "君との約束を忘れない。".into(),
            translation: "Aku tidak akan melupakan janji denganmu.".into(),
            explanation: "Kata benda.".into(),
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        let note_id = desktop_add_note(&client, &settings, &card)
            .await
            .expect("add note");
        assert_eq!(note_id, 1_700_000_001);
        let reqs = handle.await.expect("server");
        assert_eq!(reqs[3]["action"], "addNote");

        let (dup_url, _dup_handle) = mock_anki(vec![
            json!({"result": ["Expression", "Reading"], "error": null}),
            json!({"result": [42], "error": null}),
        ])
        .await;
        let dup_settings = AnkiSettings {
            url: dup_url,
            ..AnkiSettings::default()
        };
        let err = desktop_add_note(&client, &dup_settings, &card)
            .await
            .expect_err("duplicate");
        assert_eq!(err, AnkiError::Duplicate);
    }

    #[tokio::test]
    async fn reports_unreachable_when_anki_is_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let settings = AnkiSettings {
            url: format!("http://127.0.0.1:{port}"),
            ..AnkiSettings::default()
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        let status = desktop_status(&client, &settings).await;
        assert!(!status.available);
        assert!(status.error.is_some());
    }
}
