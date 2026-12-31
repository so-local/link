"use client";

import { useSyncExternalStore } from "react";
import type { BackgroundSettings } from "@link-flowers/shared";

function watchSystem(changed: () => void) {
  const query = matchMedia("(prefers-color-scheme: dark)");
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
}
const systemDark = () => matchMedia("(prefers-color-scheme: dark)").matches;
const noSubscription = () => () => {};
const light = () => false;

export function useDarkAppearance(scheme: BackgroundSettings["colorScheme"]) {
  const followsSystem = scheme === "system";
  const dark = useSyncExternalStore(followsSystem ? watchSystem : noSubscription, followsSystem ? systemDark : light, light);
  return scheme === "dark" || followsSystem && dark;
}
