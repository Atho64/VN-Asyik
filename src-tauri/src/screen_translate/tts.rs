//! Local Japanese Text-to-Speech (Windows SAPI / Android `TextToSpeech`).
//! Never sends text or audio to external cloud services.

use crate::commands::{CommandError, CommandResult};

const MAX_TTS_CHARS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TtsError {
    #[error("text to speak cannot be empty")]
    Empty,
    #[error("no local Japanese TTS voice is installed on this device")]
    NoJapaneseVoice,
    #[error("local TTS is not supported on this platform")]
    Unsupported,
    #[error("could not start local speech synthesis: {0}")]
    Failed(String),
}

impl TtsError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Empty => "screen_translate_tts_empty",
            Self::NoJapaneseVoice => "screen_translate_tts_no_voice",
            Self::Unsupported => "screen_translate_tts_unsupported",
            Self::Failed(_) => "screen_translate_tts_failed",
        }
    }
}

impl From<TtsError> for CommandError {
    fn from(err: TtsError) -> Self {
        Self::new(err.code(), err.to_string())
    }
}

/// Speak Japanese `text` locally using the system TTS voice, stopping any prior utterance.
///
/// # Errors
/// Returns [`CommandError`] if `text` is empty, no local Japanese voice exists,
/// or speech synthesis is unsupported on the current platform.
pub async fn speak(text: &str) -> CommandResult<()> {
    let cleaned: String = text
        .trim()
        .chars()
        .filter(|ch| !ch.is_control() || *ch == ' ')
        .take(MAX_TTS_CHARS)
        .collect();
    if cleaned.is_empty() {
        return Err(TtsError::Empty.into());
    }

    #[cfg(windows)]
    {
        return windows_tts::speak(cleaned)
            .await
            .map_err(CommandError::from);
    }

    #[cfg(target_os = "android")]
    {
        return super::android::speak(&cleaned).await;
    }

    #[allow(unreachable_code)]
    Err(TtsError::Unsupported.into())
}

#[cfg(windows)]
mod windows_tts {
    #![allow(unsafe_code)]
    use std::sync::{OnceLock, mpsc};

    use tokio::sync::oneshot;
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPCAT_VOICES, SVSFIsNotXML,
        SVSFPurgeBeforeSpeak, SVSFlagsAsync, SpObjectTokenCategory, SpVoice,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::core::{PCWSTR, w};

    use super::TtsError;

    struct SpeakJob {
        text: String,
        reply: oneshot::Sender<Result<(), TtsError>>,
    }

    static WORKER: OnceLock<mpsc::Sender<SpeakJob>> = OnceLock::new();

    fn spawn_worker() -> mpsc::Sender<SpeakJob> {
        let (tx, rx) = mpsc::channel::<SpeakJob>();
        std::thread::Builder::new()
            .name("vn-asyik-sapi-tts".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let voice: Option<ISpVoice> = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok();
                let mut selected_ja = false;

                while let Ok(job) = rx.recv() {
                    let Some(voice) = voice.as_ref() else {
                        let _ = job.reply.send(Err(TtsError::Failed(
                            "SAPI voice COM object unavailable".to_owned(),
                        )));
                        continue;
                    };
                    if !selected_ja {
                        let found = select_japanese_voice(voice);
                        if let Err(err) = found {
                            let _ = job.reply.send(Err(err));
                            continue;
                        }
                        selected_ja = true;
                    }
                    let mut wide: Vec<u16> = job.text.encode_utf16().collect();
                    wide.push(0);
                    #[allow(clippy::cast_sign_loss)]
                    let flags = (SVSFlagsAsync.0 | SVSFPurgeBeforeSpeak.0 | SVSFIsNotXML.0) as u32;
                    let result = voice
                        .Speak(PCWSTR(wide.as_ptr()), flags, None)
                        .map_err(|err| TtsError::Failed(err.to_string()));
                    let _ = job.reply.send(result);
                }
                CoUninitialize();
            })
            .expect("spawn sapi tts thread");
        tx
    }

    unsafe fn select_japanese_voice(voice: &ISpVoice) -> Result<(), TtsError> {
        unsafe {
            let category: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)
                    .map_err(|err| TtsError::Failed(err.to_string()))?;
            category
                .SetId(SPCAT_VOICES, false)
                .map_err(|err| TtsError::Failed(err.to_string()))?;
            let tokens = category
                .EnumTokens(w!("Language=411"), PCWSTR::null())
                .map_err(|_| TtsError::NoJapaneseVoice)?;
            let mut token: Option<ISpObjectToken> = None;
            let mut fetched = 0_u32;
            tokens
                .Next(1, &raw mut token, Some(&raw mut fetched))
                .map_err(|_| TtsError::NoJapaneseVoice)?;
            let Some(token) = token.filter(|_| fetched > 0) else {
                return Err(TtsError::NoJapaneseVoice);
            };
            voice
                .SetVoice(&token)
                .map_err(|err| TtsError::Failed(err.to_string()))?;
            Ok(())
        }
    }

    pub async fn speak(text: String) -> Result<(), TtsError> {
        let sender = WORKER.get_or_init(spawn_worker);
        let (reply_tx, reply_rx) = oneshot::channel();
        sender
            .send(SpeakJob {
                text,
                reply: reply_tx,
            })
            .map_err(|_| TtsError::Failed("TTS worker stopped".to_owned()))?;
        reply_rx
            .await
            .map_err(|_| TtsError::Failed("TTS worker dropped reply".to_owned()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_empty_tts_input() {
        let err = speak("   \n\t ").await.expect_err("empty text");
        assert_eq!(err.code, "screen_translate_tts_empty");
    }
}
