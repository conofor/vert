//! Cloud translation providers: DeepL and any OpenAI-compatible chat API.
//!
//! Nothing here runs unless the user asks for it (`--cloud deepl`,
//! `--cloud openai`). Without a key, or when the network or the provider fails,
//! the engine translates offline instead, so a broken connection never stops a
//! translation.

use std::time::Duration;

use serde_json::Value;

use crate::lang::Lang;

/// A provider that translates by asking a service over the network.
pub trait CloudProvider: Send + Sync {
    /// The name the user typed.
    fn name(&self) -> &'static str;

    /// Translates `text` from `from` into `to`; both are language codes.
    fn translate(&self, text: &str, from: &str, to: &str) -> Result<String, CloudError>;
}

/// What can go wrong with a cloud provider.
#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    /// The request could not be made.
    #[error("{0}")]
    Request(String),
    /// The provider answered with an error.
    #[error("the provider answered {status}: {message}")]
    Status { status: u16, message: String },
    /// The answer did not have the expected shape.
    #[error("the answer does not contain a translation: {0}")]
    Shape(String),
    /// The provider needs a key that is not configured.
    #[error("no key: set {0}")]
    NoKey(&'static str),
}

/// The provider called `name`, when it is known: `deepl` or `openai`.
pub fn provider(name: &str, key: Option<&str>) -> Option<Box<dyn CloudProvider>> {
    let key = key.map(str::to_owned);
    match name {
        "deepl" => Some(Box::new(DeepL {
            key: key.or_else(|| variable("DEEPL_API_KEY")),
            url: variable("VERT_DEEPL_URL")
                .unwrap_or_else(|| "https://api-free.deepl.com/v2/translate".to_owned()),
        })),
        "openai" => Some(Box::new(OpenAi {
            key: key.or_else(|| variable("OPENAI_API_KEY")),
            url: variable("VERT_OPENAI_URL")
                .unwrap_or_else(|| "https://api.openai.com/v1".to_owned()),
            model: variable("VERT_OPENAI_MODEL").unwrap_or_else(|| "gpt-4o-mini".to_owned()),
        })),
        _ => None,
    }
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}

/// Sends a JSON request and reads a JSON answer.
fn send(request: ureq::Request, body: &Value) -> Result<Value, CloudError> {
    let response = request.send_json(body).map_err(|error| match error {
        ureq::Error::Status(status, response) => {
            let message = response
                .into_json::<Value>()
                .ok()
                .and_then(|value| {
                    value
                        .get("message")
                        .or_else(|| value.pointer("/error/message"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "no details".to_owned());
            CloudError::Status { status, message }
        }
        ureq::Error::Transport(transport) => CloudError::Request(transport.to_string()),
    })?;
    response
        .into_json::<Value>()
        .map_err(|error| CloudError::Shape(error.to_string()))
}

/// DeepL, https://developers.deepl.com/api-reference/translate.
struct DeepL {
    key: Option<String>,
    url: String,
}

impl CloudProvider for DeepL {
    fn name(&self) -> &'static str {
        "deepl"
    }

    fn translate(&self, text: &str, from: &str, to: &str) -> Result<String, CloudError> {
        let key = self
            .key
            .as_deref()
            .ok_or(CloudError::NoKey("DEEPL_API_KEY"))?;
        let mut body = serde_json::json!({
            "text": [text],
            "target_lang": to.to_uppercase(),
        });
        if !from.is_empty() {
            body["source_lang"] = Value::String(from.to_uppercase());
        }
        let request = agent()
            .post(&self.url)
            .set("Authorization", &format!("DeepL-Auth-Key {key}"));
        let answer = send(request, &body)?;
        answer
            .pointer("/translations/0/text")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .ok_or_else(|| CloudError::Shape(answer.to_string()))
    }
}

/// Any server that speaks the OpenAI chat API, including local ones.
struct OpenAi {
    key: Option<String>,
    url: String,
    model: String,
}

impl CloudProvider for OpenAi {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn translate(&self, text: &str, from: &str, to: &str) -> Result<String, CloudError> {
        let key = self
            .key
            .as_deref()
            .ok_or(CloudError::NoKey("OPENAI_API_KEY"))?;
        let prompt = format!(
            "Translate from {} into {}. Answer with the translation only.",
            Lang::new(from).english_name(),
            Lang::new(to).english_name()
        );
        let body = serde_json::json!({
            "model": self.model,
            "temperature": 0,
            "messages": [
                {"role": "system", "content": prompt},
                {"role": "user", "content": text},
            ],
        });
        let request = agent()
            .post(&format!(
                "{}/chat/completions",
                self.url.trim_end_matches('/')
            ))
            .set("Authorization", &format!("Bearer {key}"));
        let answer = send(request, &body)?;
        answer
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .ok_or_else(|| CloudError::Shape(answer.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A server that answers one request with `answer` and returns the request.
    fn mock(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a connection");
            let mut request = String::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).expect("a request");
                if read == 0 {
                    break;
                }
                request.push_str(&String::from_utf8_lossy(&buffer[..read]));
                let Some(split) = request.find("\r\n\r\n") else {
                    continue;
                };
                let head = &request[..split];
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                if request.len() - split - 4 >= length {
                    break;
                }
            }
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            stream.write_all(reply.as_bytes()).expect("a reply");
            request
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[test]
    fn deepl_sends_and_reads_the_documented_shape() {
        let (url, server) =
            mock(r#"{"translations":[{"detected_source_language":"EN","text":"кошка"}]}"#);
        let deepl = DeepL {
            key: Some("test-key".into()),
            url: format!("{url}/v2/translate"),
        };
        assert_eq!(deepl.translate("cat", "en", "ru").unwrap(), "кошка");
        let request = server.join().unwrap();
        assert!(request.contains("DeepL-Auth-Key test-key"), "{request}");
        assert!(request.contains("\"target_lang\":\"RU\""), "{request}");
        assert!(request.contains("\"text\":[\"cat\"]"), "{request}");
    }

    #[test]
    fn openai_asks_for_a_translation_only() {
        let (url, server) =
            mock(r#"{"choices":[{"message":{"role":"assistant","content":"кошка\n"}}]}"#);
        let openai = OpenAi {
            key: Some("sk-test".into()),
            url,
            model: "gpt-test".into(),
        };
        assert_eq!(openai.translate("cat", "en", "ru").unwrap(), "кошка");
        let request = server.join().unwrap();
        assert!(request.contains("Bearer sk-test"), "{request}");
        assert!(request.contains("gpt-test"), "{request}");
        assert!(
            request.contains("Translate from English into Russian"),
            "{request}"
        );
    }

    #[test]
    fn a_provider_without_a_key_says_which_variable_is_needed() {
        let deepl = DeepL {
            key: None,
            url: "http://127.0.0.1:9/".into(),
        };
        let error = deepl.translate("cat", "en", "ru").unwrap_err();
        assert!(
            matches!(error, CloudError::NoKey("DEEPL_API_KEY")),
            "{error}"
        );
    }
}
