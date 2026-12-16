// Writes Link Up's picture into its agent's folder, from the sunflower's
// own head art, so the readymade agent always carries Local Link's mark:
// `npm run picture` in this package, after the flower changes.

import { writeFileSync } from "node:fs";
import { linkUpPicture, linkUpPicturePath } from "./picture-file";

writeFileSync(linkUpPicturePath, linkUpPicture());
console.log(`wrote ${linkUpPicturePath}`);
