use super::provider::{TranscriptResult, TranscriptionError, TranscriptionProvider};
use async_trait::async_trait;
use std::time::Duration;

const BASE: &str = "http://127.0.0.1:8765";
// The front-end preflight and the recording worker can arrive concurrently.
static START: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tauri::command]
pub async fn gigaam_ensure_ready() -> Result<bool, String> {
    GigaAm::connect().await.map(|_| true)
}

#[cfg(windows)]
fn launch() -> Result<std::process::Child, String> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = exe.parent().ok_or("Cannot locate Meetily")?;
    let script = folder.join("gigaam").join("gigaam_local.py");
    if !script.is_file() {
        return Err(
            "Missing gigaam/gigaam_local.py beside meetily.exe. Restore the GigaAM folder.".into(),
        );
    }
    let log_path = std::env::temp_dir().join("meetily-gigaam-startup.log");
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    Command::new("uv.exe")
        .current_dir(folder)
        .args(["run", "--python", "3.11"])
        .arg(script)
        .arg("--parent")
        .arg(std::process::id().to_string())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("Could not launch uv.exe. Check that uv is on PATH. {e}"))
}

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
        let _guard = START.lock().await;
        if engine.is_model_loaded().await {
            return Ok(engine);
        }
        #[cfg(not(windows))]
        return Err("Start the local GigaAM server on port 8765.".into());
        #[cfg(windows)]
        {
            let mut child = launch()?;
            let limit = tokio::time::Instant::now() + Duration::from_secs(90);
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if engine.is_model_loaded().await {
                    return Ok(engine);
                }
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    return Err(format!("GigaAM exited ({status}). Check %TEMP%/meetily-gigaam-startup.log and port 8765."));
                }
                if tokio::time::Instant::now() >= limit {
                    return Err("GigaAM is still starting. Check %TEMP%/meetily-gigaam-startup.log and retry.".into());
                }
            }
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
        assert!(gigaam_ensure_ready().await.unwrap());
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
