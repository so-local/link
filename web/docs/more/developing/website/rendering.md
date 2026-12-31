# Rendering Extensions

The page renderer accepts optional header, breadcrumb, pagination and card-rendering slots through `rendering`.
Markdown component overrides let another website render its own content while sharing the documentation layout and standard links.

## Markdown Collections

The shared formatter supports page metadata and `:::cards` collections on every
website. [Markdown Pages](markdown.md) explains their syntax, primary images,
responsive layout and validation, including an example rendered by the docs site.

## Background Slot

The shared root layout accepts an optional `background` React node, with the flower field (`@link-flowers/browser`) as its default. A host supplies its own background at that layout boundary, beside the changing page content, so client navigation preserves the mounted artwork and its animation. The shared package owns the slot and has no dependency on the host's renderer.

## Site Header Slot

The shared root layout accepts an optional `header` React node before the main content and its page navigation. A host supplies semantic branding or other site-wide content once at this boundary. It persists during navigation independently of each page's heading, while sites that omit the slot keep their existing layout.

## Visit Counts

Plausible Analytics counts a site's visits without cookies or personal data, in production alone. Each site has a Plausible script of its own and the hostnames it's served at in production, and the shared root layout accepts them as an optional `analytics` React node. The docs site passes its script and `docs.local.link` from `apps/docs/src/constants.ts`, and a site that omits the slot counts nothing.

### Production Hostnames

The package's `Analytics` component (`@link-web/site/analytics`) writes one inline script. On a production hostname that script loads Plausible without blocking the page and starts its queue. On any other hostname, such as a preview or a machine running the site, it does nothing.
