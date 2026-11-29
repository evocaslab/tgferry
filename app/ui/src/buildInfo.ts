// The build (version, commit, date) for the texts a person copies. Asked from the backend when a copy button is
// pressed, not at mount; `null` when the backend does not answer (the details are then copied without it).
import { about } from "./api/queries";
import type { BuildInfo } from "./copyDetails";

export async function loadBuildInfo(): Promise<BuildInfo | null> {
  try {
    const info = await about();
    return { version: info.version, commit: info.commit, build_date: info.build_date };
  } catch {
    return null;
  }
}
