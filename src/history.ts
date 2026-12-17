/// <reference types="vite/client" />
import changelog from "../CHANGELOG.md?raw";

export type Release = { version: string; date: string; title: string; notes: string[] };

// Keep release dates as calendar dates. Multiple releases may share a date.
// Only numbered sections belong here, never the Unreleased working notes.
export function parseHistory(markdown: string): Release[] {
  const history: Release[] = [];
  for (const section of markdown.replace(/\r\n?/g, "\n").split(/^## /m)) {
    const header = /^\[([^\]]+)\] - (\d{4}-\d{2}-\d{2})\n/.exec(section);
    if (!header) continue;
    const [, version, date] = header;
    const title = /^### (.+)$/m.exec(section)?.[1] ?? "Release notes";
    const notes = Array.from(section.matchAll(/^- (.+(?:\n[ \t]+.+)*)/gm), match =>
      match[1].replace(/\n[ \t]+/g, " ").replace(/\*\*|`/g, "").trim()
    );
    history.push({ version, date, title, notes });
  }
  return history;
}

export const HISTORY = parseHistory(changelog);
