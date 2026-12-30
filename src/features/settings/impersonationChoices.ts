import type { SelectMenuOption } from "../../components/primitives/SelectMenu";
import type { ImpersonatedBrowser, ImpersonationProfileInfo } from "../../domain/types";

const MATCH_CLIENT_CHOICE = "matchClient";

export function buildBrowserOptions(
  profiles: readonly ImpersonationProfileInfo[],
  disabled: boolean,
): readonly SelectMenuOption<string>[] {
  const profileOptions = profiles.map((info) => ({
    value: info.profile,
    label: info.label,
    disabled,
  }));
  return [{ value: MATCH_CLIENT_CHOICE, label: "Match client", disabled }, ...profileOptions];
}

export function browserChoiceFor(browser: ImpersonatedBrowser): string {
  if (browser.kind === "profile") {
    return browser.profile;
  }
  return MATCH_CLIENT_CHOICE;
}

export function parseBrowserChoice(
  choice: string,
  profiles: readonly ImpersonationProfileInfo[],
): ImpersonatedBrowser {
  const chosenProfile = profiles.find((info) => info.profile === choice);
  if (chosenProfile === undefined) {
    return { kind: "matchClient" };
  }
  return { kind: "profile", profile: chosenProfile.profile };
}
