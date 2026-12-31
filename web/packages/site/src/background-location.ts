import { validateObserver } from "@link-flowers/shared";

/** The hosting edge derives these approximate coordinates from the request's IP address. */
export function GET(request: Request): Response {
  const latitude = request.headers.get("x-vercel-ip-latitude")?.trim();
  const longitude = request.headers.get("x-vercel-ip-longitude")?.trim();
  const headers = { "Cache-Control": "private, no-store" };
  if (!latitude || !longitude) return new Response(null, { status: 204, headers });
  try {
    const observer = validateObserver({ latitude: Number(latitude), longitude: Number(longitude) });
    return Response.json({ latitude: Math.round(observer.latitude * 10) / 10, longitude: Math.round(observer.longitude * 10) / 10 }, { headers });
  } catch (error) {
    console.warn("Invalid hosting location metadata", error);
    return new Response(null, { status: 204, headers });
  }
}
