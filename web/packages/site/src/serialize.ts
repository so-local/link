import type { Root } from "mdast";
import remarkStringify from "remark-stringify";
import { markdown } from "./format";

const writer = markdown().use(remarkStringify);

/** Export Markdown without making readers load its compiler. */
export function serializeMarkdown(tree: Root): string {
  return writer.stringify(tree);
}
