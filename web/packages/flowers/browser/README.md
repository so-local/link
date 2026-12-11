# Browser SVG Components

Browser SVG Components holds the React artwork and animation for browser hosts.

## Start Me's Picture

The readymade agent Start Me's picture is the sunflower's own head, on
Start Me's sky blue, in the readymade agents' picture style. `art.tsx`
draws it, and the package's test holds the file in Start Me's folder
equal to that drawing. After the flower changes, write the file again
with `npm run picture` in this package.

## Docs

- [Flowers](../docs/more/developing/website/flowers/README.md): Render a configurable animated sunflower or a field background

## Code

- [`art.tsx`](art.tsx): Scene artwork at rest, a head a server draws, and Start Me's picture
- [`controller.ts`](controller.ts): Animation lifecycle and SVG attribute updates
- [`index.tsx`](index.tsx): Public component exports
- [`picture.tsx`](picture.tsx): Writes Start Me's picture into its folder
- [`scene.tsx`](scene.tsx): Shared vector scene
