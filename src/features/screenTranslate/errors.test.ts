import { describe, expect, it } from "vitest";

import { createTranslator } from "@/i18n";
import { en } from "@/i18n/en";
import { id } from "@/i18n/id";
import { screenTranslateErrorText } from "./errors";

describe("screenTranslateErrorText", () => {
  it("maps snake_case backend codes to localized provider messages", () => {
    expect(
      screenTranslateErrorText(
        createTranslator("en"),
        "screen_translate_provider_url_invalid",
        "raw backend text",
      ),
    ).toBe(en["screenTranslate.error.providerUrlInvalid"]);
    expect(
      screenTranslateErrorText(
        createTranslator("id"),
        "screen_translate_provider_key_rejected",
        "raw backend text",
      ),
    ).toBe(id["screenTranslate.error.providerKeyRejected"]);
    expect(
      screenTranslateErrorText(
        createTranslator("id"),
        "screen_translate_profile_invalid",
        "raw backend text",
      ),
    ).toBe(id["screenTranslate.error.profileInvalid"]);
  });

  it("keeps legacy aliases and falls back for unknown codes", () => {
    expect(
      screenTranslateErrorText(
        createTranslator("en"),
        "screen_translate_invalid_api_key",
        "raw backend text",
      ),
    ).toBe(en["screenTranslate.error.invalidApiKey"]);
    expect(
      screenTranslateErrorText(
        createTranslator("id"),
        "some_unknown_code",
        "fallback text",
      ),
    ).toBe("fallback text");
  });
});
