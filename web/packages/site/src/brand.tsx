// The wordmark above every page: the sunflower and the site's name,
// linking to each website's own home page. Its look is globals.css's `.site-brand`, and its name
// look.ts's, which an app that can't read CSS draws from too.

import Link from "next/link";
import { FlowerSvg } from "@link-flowers/browser";
import { brand } from "./look";
import { columns, frame } from "./card";
import { BackgroundControls } from "@link-flowers/browser/controls";
import { BackgroundInterface } from "@link-flowers/browser/preferences";

export default function Brand({ href = "/", site = "home" }: { href?: string; site?: "home" | "docs" | "cloud" }) {
  const name = site === "docs" ? "docs.local.link" : site === "cloud" ? "cloud.local.link" : brand.name;
  return (
    <header className="site-header">
      <div className={`site-brand-frame ${frame}`}>
        <div className={columns}>
          <div className="site-header-toolbar lg:col-start-2">
            <div className="site-brand">
              <Link href={href}>
                <span className="site-brand-flower" aria-hidden>
                  <FlowerSvg framing="head" paused interactive={false} />
                </span>
                <span>{name}</span>
              </Link>
            </div>
            <BackgroundControls />
          </div>
        </div>
      </div>
      <BackgroundInterface><div className={frame}><div id="site-navigation" /></div></BackgroundInterface>
    </header>
  );
}
