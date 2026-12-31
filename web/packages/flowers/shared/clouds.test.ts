import assert from "node:assert/strict";
import test from "node:test";
import { cloudConstants, cloudPanOffset, cloudPulse, cloudX, createClouds } from "./clouds";
import { createField, groundPath } from "./field";
import { motionConstants, sceneDefaults } from "./settings";

test("clouds reserve a band of sky above the hills at their maximum animated size", () => {
  for (const [width, height] of [[1440, 960], [390, 844], [3440, 180], [768, 1024]]) {
    const ground = groundPath(createField(width, height, sceneDefaults), width, height, sceneDefaults);
    for (const cloud of createClouds(width, height, ground.horizon, sceneDefaults.skyStrength)) {
      const bottom = cloud.y + cloudConstants.bottom * cloud.scale * (1 + cloudConstants.breathY) + sceneDefaults.skyStrength * motionConstants.skyVertical + motionConstants.skyDriftY;
      assert.ok(ground.horizon - bottom >= Math.max(cloudConstants.minimumGap, height * cloudConstants.gap) - .000001);
    }
  }
});

test("clouds drift right and wrap only while fully outside the viewport", () => {
  const width = 1440;
  for (const cloud of createClouds(width, 960, 550, 30)) {
    assert.ok(cloudX(cloud, width, 1000) > cloudX(cloud, width, 0));
    const wrap = (width + cloud.padding - cloud.x) * motionConstants.cloudPeriod / (width * cloud.speed);
    const extent = cloudConstants.halfWidth * cloud.scale * (1 + cloudConstants.breathX) + 30;
    assert.ok(cloudX(cloud, width, wrap - 1) - extent > width);
    assert.ok(cloudX(cloud, width, wrap + 1) + extent < 0);
    const period = (width + 2 * cloud.padding) * motionConstants.cloudPeriod / (width * cloud.speed);
    for (const cycle of [1, 100, 10000]) {
      assert.ok(Math.abs(cloudX(cloud, width, period * cycle) - cloudX(cloud, width, 0)) < .000001, "clouds return after every complete crossing");
      assert.ok(cloudX(cloud, width, period * cycle + wrap + 1) + extent < 0, "clouds reenter from the left on later cycles");
    }
    assert.notEqual(cloudPulse(0, cloud.phase), cloudPulse(6000, cloud.phase));
  }
});

test("panning up frames full clouds lower in the sky without inheriting hill clearance", () => {
  const skyStrength = 30, parallax = skyStrength * motionConstants.skyVertical + motionConstants.skyDriftY;
  for (const [width, height] of [[1440, 960], [390, 844], [3440, 180], [768, 1024], [480, 120]]) {
    const clouds = createClouds(width, height, height * .55, skyStrength);
    const otherHorizon = createClouds(width, height, height * .3, skyStrength);
    for (const [index, cloud] of clouds.entries()) {
      assert.equal(cloudPanOffset(cloud, 0), 0);
      assert.ok(cloud.skyY > cloud.y);
      assert.equal(cloudPanOffset(cloud, 50), cloudPanOffset(cloud, 100) / 2);
      assert.ok(Math.abs(cloud.y + cloudPanOffset(cloud, 100) - otherHorizon[index].skyY) < .000001);
      assert.ok(cloud.skyY - cloudConstants.top * cloud.scale * (1 + cloudConstants.breathY) - parallax >= -.000001);
      assert.ok(cloud.skyY + cloudConstants.bottom * cloud.scale * (1 + cloudConstants.breathY) + parallax <= height + .000001);
    }
    assert.ok(clouds[clouds.length - 1].skyY > height * .5);
  }
});
