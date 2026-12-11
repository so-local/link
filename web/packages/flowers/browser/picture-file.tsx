// Start Me's picture as its file in the readymade agent's folder holds it.

import { fileURLToPath } from "node:url";
import { renderToStaticMarkup } from "react-dom/server";
import { StartMePicture } from "./art";

/** Where Start Me's picture lives, in the public workspace's readymade agents. */
export const startMePicturePath = fileURLToPath(new URL("../../../../agents/readymade/start-me/Agents/start-me/agent/picture.svg", import.meta.url));

/** Start Me's picture, the file's whole text. */
export function startMePicture(): string {
  return renderToStaticMarkup(<StartMePicture />) + "\n";
}
