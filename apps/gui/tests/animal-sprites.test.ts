import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  ANIMAL_SPECIES,
  renderAnimalAvatarSvg,
  resolveAnimalSpecies,
} from "../src/studio/animal-sprites.ts";

describe("animal-sprites", () => {
  it("defines 8 distinct species with unique ids and legacyIds", () => {
    assert.equal(ANIMAL_SPECIES.length, 8);
    assert.equal(new Set(ANIMAL_SPECIES.map((s) => s.id)).size, 8);
    assert.equal(new Set(ANIMAL_SPECIES.map((s) => s.legacyId)).size, 8);
  });

  it("keeps every head frame strictly 11 rows by 18 columns", () => {
    for (const species of ANIMAL_SPECIES) {
      for (const frameName of ["open", "blink", "happy", "alert"] as const) {
        const rows = species.heads[frameName];
        assert.equal(rows.length, 11, `${species.id}.${frameName} row count`);
        rows.forEach((row, idx) => {
          assert.equal(row.length, 18, `${species.id}.${frameName}[${idx}] width`);
        });
      }
    }
  });

  it("resolves both primary and legacy avatar ids and renders crisp SVG portraits", () => {
    assert.equal(resolveAnimalSpecies("fox").id, "warm-terracotta");
    assert.equal(resolveAnimalSpecies("panda").label, "熊猫");
    assert.equal(resolveAnimalSpecies("unknown-id").id, "ink-blue");

    for (const species of ANIMAL_SPECIES) {
      const svg = renderAnimalAvatarSvg(species.id);
      assert.ok(svg.startsWith('<svg viewBox="0 0 18 18" shape-rendering="crispEdges"'));
      assert.ok(svg.includes(species.palette.bg));
      assert.equal(renderAnimalAvatarSvg(species.legacyId), svg);
    }
  });
});
