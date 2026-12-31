import assert from "node:assert/strict";
import test from "node:test";
import { GET } from "./background-location.ts";

test("IP coordinates are approximate and never shared through a response cache", async () => {
  const response = GET(new Request("https://example.test/api/background/location", { headers: { "x-vercel-ip-latitude": "51.5074", "x-vercel-ip-longitude": "-0.1278" } }));
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { latitude: 51.5, longitude: -0.1 });
  assert.equal(response.headers.get("Cache-Control"), "private, no-store");
});

test("unavailable optional host coordinates return no content rather than an error", t => {
  const warnings = t.mock.method(console, "warn", () => {});
  for (const [latitude, longitude] of [["", ""], [" ", "20"], ["91", "0"], ["0", "181"], ["NaN", "0"], ["Infinity", "0"], ["north", "east"]]) {
    const response = GET(new Request("https://example.test/api/background/location", { headers: { "x-vercel-ip-latitude": latitude, "x-vercel-ip-longitude": longitude } }));
    assert.equal(response.status, 204);
    assert.equal(response.body, null);
    assert.equal(response.headers.get("Cache-Control"), "private, no-store");
  }
  assert.equal(warnings.mock.calls.length, 5);
});

test("zero latitude and longitude remain valid IP coordinates", async () => {
  const response = GET(new Request("https://example.test/api/background/location", { headers: { "x-vercel-ip-latitude": "0", "x-vercel-ip-longitude": "0" } }));
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { latitude: 0, longitude: 0 });
});
