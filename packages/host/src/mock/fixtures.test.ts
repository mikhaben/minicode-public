import { expect, it } from "vitest";
import { recordedFixtures } from "./wire";
import { validateRecordedFixtures } from "./validate.testHelpers";

const modules = import.meta.glob("./fixtures/**/*.ts", { eager: true });
it("every fixture module records wire data and all recorded values conform to the protocol", () => {
  const files = Object.keys(modules);
  expect(files.length).toBeGreaterThan(0);
  for (const file of files) {
    expect(recordedFixtures.some((fixture) => fixture.file.includes(file.slice(2))), `no wire fixture recorded by ${file}`).toBe(true);
  }
  expect(validateRecordedFixtures()).toEqual([]);
});
