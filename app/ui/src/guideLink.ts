// "See the Guide" links: a screen asks for a Guide section, the app shell opens the Guide tab and the Guide screen
// scrolls to the heading with that id (headings carry `{#id}` in docs/GUIDE*.md).
import { ref } from "vue";

export type GuideSection = "why-two" | "keys" | "login" | "move" | "problems" | "data";

/** The section to show; the shell switches to the Guide tab, the Guide screen scrolls and clears it. */
export const guideTarget = ref<GuideSection | null>(null);

export function openGuide(section: GuideSection): void {
  guideTarget.value = section;
}
