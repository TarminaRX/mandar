import { describe, expect, it } from "vitest";
import type { ImpersonationProfile, ImpersonationProfileInfo } from "../../../domain/types";
import {
  browserChoiceFor,
  buildBrowserOptions,
  parseBrowserChoice,
} from "../impersonationChoices";

const PROFILES: readonly ImpersonationProfileInfo[] = [
  { profile: "chrome154" as ImpersonationProfile, label: "Chrome 154" },
  { profile: "firefox160" as ImpersonationProfile, label: "Firefox 160" },
];

describe("impersonation choices", () => {
  it("lists matching the client before the fixed browsers", () => {
    const labels = buildBrowserOptions(PROFILES, false).map((option) => option.label);
    expect(labels).toEqual(["Match client", "Chrome 154", "Firefox 160"]);
  });

  it("turns every option back into the browser it stands for", () => {
    for (const option of buildBrowserOptions(PROFILES, false)) {
      const browser = parseBrowserChoice(option.value, PROFILES);
      expect(browserChoiceFor(browser)).toBe(option.value);
    }
  });

  it("falls back to matching the client for an unknown choice", () => {
    expect(parseBrowserChoice("netscape4", PROFILES)).toEqual({ kind: "matchClient" });
  });
});
