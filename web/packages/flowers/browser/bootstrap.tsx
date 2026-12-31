import { appearanceScript } from "./preferences-storage";

/** Native head execution restores appearance before the page can paint. */
export function BackgroundBootstrap() {
  return <script id="local-link-appearance" dangerouslySetInnerHTML={{ __html: appearanceScript }} />;
}
