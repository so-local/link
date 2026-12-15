// Link Up's picture as its file in the readymade agent's folder holds it.

import { fileURLToPath } from "node:url";
import { renderToStaticMarkup } from "react-dom/server";
import { LinkUpPicture } from "./art";

/** Where Link Up's picture lives, in the public workspace's readymade agents. */
export const linkUpPicturePath = fileURLToPath(new URL("../../../../agents/readymade/link-up/Agents/link-up/agent/picture.svg", import.meta.url));

/** Link Up's picture, the file's whole text. */
export function linkUpPicture(): string {
  return renderToStaticMarkup(<LinkUpPicture />) + "\n";
}
