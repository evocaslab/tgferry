// The only file that talks to Tauri: one `call` command, named by a row of the generated command table.
import { invoke } from "@tauri-apps/api/core";
import type { ApiError } from "./generated";
import type { CommandMap, CommandName } from "./generated/commands";

export type Args<N extends CommandName> = CommandMap[N]["args"];
export type Returns<N extends CommandName> = CommandMap[N]["returns"];

/** Make anything a failed call throws into the backend's ApiError shape. */
export function toApiError(e: unknown): ApiError {
  if (typeof e === "object" && e !== null && "code" in e && "message" in e) {
    return e as ApiError;
  }
  return { code: "internal", message: String(e) };
}

export async function call<N extends CommandName>(name: N, args?: Args<N>): Promise<Returns<N>> {
  try {
    return (await invoke("call", { name, args: args ?? null })) as Returns<N>;
  } catch (e) {
    throw toApiError(e);
  }
}
