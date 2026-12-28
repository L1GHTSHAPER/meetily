use super::provider::{TranscriptResult, TranscriptionError, TranscriptionProvider};
use async_trait::async_trait;
use std::time::Duration;

const BASE: &str = "http://127.0.0.1:8765";
const OFFLINE: &str = "GigaAM V4 is unavailable. Run gigaam/Start.cmd and wait for startup.";
pub struct GigaAm(reqwest::Client);

impl GigaAm {
    pub async fn connect() -> Result<Self, String> {
        let engine = Self(
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(120))
                .build()
                .map_err(|e| e.to_string())?,
        );
        if engine.is_model_loaded().await {
            Ok(engine)
        } else {
            Err(OFFLINE.into())
        }
    }
}

#[async_trait]
impl TranscriptionProvider for GigaAm {
    async fn transcribe(
        &self,
        audio: Vec<f32>,
        _language: Option<String>,
    ) -> Result<TranscriptResult, TranscriptionError> {
        let pcm: Vec<u8> = audio
            .into_iter()
            .flat_map(|x| ((x.clamp(-1., 1.) * 32767.) as i16).to_le_bytes())
            .collect();
        let response = self
            .0
            .post(format!("{BASE}/meetily/pcm"))
            .header("Content-Type", "application/octet-stream")
            .body(pcm)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| TranscriptionError::EngineFailed(format!("GigaAM: {e}")))?;
        #[derive(serde::Deserialize)]
        struct Answer {
            text: String,
        }
        let answer = response
            .json::<Answer>()
            .await
            .map_err(|_| TranscriptionError::EngineFailed("Invalid GigaAM response".into()))?;
        Ok(TranscriptResult {
            text: answer.text,
            confidence: None,
            is_partial: false,
        })
    }
    async fn is_model_loaded(&self) -> bool {
        let Ok(r) = self
            .0
            .get(format!("{BASE}/meetily/ready"))
            .timeout(Duration::from_secs(4))
            .send()
            .await
        else {
            return false;
        };
        r.status().is_success() && r.text().await.as_deref().ok() == Some("v4_rnnt")
    }
    async fn get_current_model(&self) -> Option<String> {
        Some("v4_rnnt".into())
    }
    fn provider_name(&self) -> &'static str {
        "gigaam"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires running GigaAM server and GIGAAM_TEST_PCM"]
    async fn russian_speech() {
        let bytes = std::fs::read(std::env::var("GIGAAM_TEST_PCM").unwrap()).unwrap();
        let samples = bytes
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
            .collect();
        let result = GigaAm::connect()
            .await
            .unwrap()
            .transcribe(samples, None)
            .await
            .unwrap();
        assert!(result.text.to_lowercase().contains("пятниц"));
    }
}
