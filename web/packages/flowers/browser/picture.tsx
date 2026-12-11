// Writes Start Me's picture into its agent's folder, from the sunflower's
// own head art, so the readymade agent always carries Local Link's mark:
// `npm run picture` in this package, after the flower changes.

import { writeFileSync } from "node:fs";
import { startMePicture, startMePicturePath } from "./picture-file";

writeFileSync(startMePicturePath, startMePicture());
console.log(`wrote ${startMePicturePath}`);
