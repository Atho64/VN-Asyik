import type { Translator } from "@/i18n";

const ALIASES: Record<string, string> = {
  secret_error: "secretError",
  invalid_api_key: "invalidApiKey",
  invalid_payload: "invalidLanguage",
  no_key_or_dict: "noKeyOrDict",
  anki_url_invalid: "ankiUrlInvalid",
  anki_unreachable: "ankiUnreachable",
  anki_android_missing: "ankiAndroidMissing",
  anki_error: "ankiError",
  anki_duplicate: "ankiDuplicate",
  anki_empty: "ankiEmpty",
  anki_unsupported: "ankiUnsupported",
  tts_empty: "ttsEmpty",
  tts_no_voice: "ttsNoVoice",
  tts_unsupported: "ttsUnsupported",
  tts_failed: "ttsFailed",
  glossary_invalid: "glossaryInvalid",
  glossary_limit: "glossaryLimit",
  glossary_no_vndb: "glossaryNoVndb",
  glossary_vndb_failed: "glossaryVndbFailed",
};

/**
 * Map stable backend error codes to localized user messages. The backend
 * keeps messages in English for logs and fallback use; the UI never shows a
 * raw code.
 */
export function screenTranslateErrorText(
  t: Translator,
  code: string,
  fallback?: string,
): string {
  const stripped = code.startsWith("screen_translate_")
    ? code.slice("screen_translate_".length)
    : code;
  const token =
    ALIASES[stripped] ??
    stripped.replace(/_([a-z0-9])/g, (_, ch: string) => ch.toUpperCase());
  const key = `screenTranslate.error.${token}`;
  const translated = t(key);
  if (translated !== key) return translated;
  return fallback ?? t("common.error");
}
