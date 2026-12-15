// A gallery of cards, each a picture over a title, a few lines of words and
// its actions: the one grid Our Agents and Partners both draw, so a card is
// the same wherever it's shown. A card's actions sit in its last row, so
// every card's actions line up along the bottom of the row it's in.

import type { ReactNode } from "react";
import { copy, cover, gallery, heading, onPicture, tag, tile } from "./card";

/** The cards, as a list. */
export function PictureGrid({ children }: { children: ReactNode }) {
  return <ul className={`${gallery} not-prose`}>{children}</ul>;
}

export function PictureCard({
  picture,
  fit = "cover",
  tags = [],
  title,
  text,
  children,
}: {
  /** The picture's address: none draws the empty cover. */
  picture?: string;
  /** `cover` fills the picture's box; `contain` shows all of it, as a logo. */
  fit?: "cover" | "contain";
  /** Words over the picture's corners, the first at the left, each in a tone. */
  tags?: { text: string; tone?: keyof typeof onPicture }[];
  title: string;
  text: string;
  /** The card's actions: its links at the left, its round buttons at the right. */
  children?: ReactNode;
}) {
  return (
    <li>
      <article className={tile}>
        <span className={cover} aria-hidden="true">
          {/* eslint-disable-next-line @next/next/no-img-element -- a card's own picture, from its owner's data */}
          {picture && <img src={picture} alt="" className={`absolute inset-0 size-full ${fit === "cover" ? "object-cover" : "object-contain p-8"}`} />}
          {tags.map(({ text: word, tone = "note" }, index) => (
            <span key={word} className={`${tag} ${onPicture[tone]} absolute top-4 ${index ? "right-4" : "left-4"}`}>{word}</span>
          ))}
        </span>
        <div className="flex flex-1 flex-col gap-4 p-6">
          <h3 className={heading}>{title}</h3>
          <p className={`${copy} flex-1`}>{text}</p>
          {children && <div className="flex flex-wrap items-center justify-between gap-3">{children}</div>}
        </div>
      </article>
    </li>
  );
}
