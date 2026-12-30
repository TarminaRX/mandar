import type { AppResult, CaTrust } from "../domain/types";
import { invokeCommand } from "./client";

export function getCaTrust(): Promise<AppResult<CaTrust>> {
  return invokeCommand<CaTrust>("get_ca_trust");
}

/** macOS shows its own password dialog, so this can take as long as the user does. */
export function installCaInKeychain(): Promise<AppResult<CaTrust>> {
  return invokeCommand<CaTrust>("install_ca_in_keychain");
}

export function removeCaFromKeychain(): Promise<AppResult<CaTrust>> {
  return invokeCommand<CaTrust>("remove_ca_from_keychain");
}
