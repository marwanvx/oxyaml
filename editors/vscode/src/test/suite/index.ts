import * as fs from "node:fs";
import * as path from "node:path";
import Mocha from "mocha";

export async function run(): Promise<void> {
  const mocha = new Mocha({
    ui: "tdd",
    color: true,
    timeout: 30000,
  });

  const scenario = process.env.OXYAML_TEST_SCENARIO;
  const testsRoot = path.resolve(__dirname);
  const files = fs
    .readdirSync(testsRoot)
    .filter((f) => f.endsWith(".test.js"))
    .filter((f) => !scenario || f.startsWith(scenario));

  for (const file of files) {
    mocha.addFile(path.resolve(testsRoot, file));
  }

  await new Promise<void>((resolve, reject) => {
    mocha.run((failures) => {
      if (failures > 0) {
        reject(new Error(`${failures} test(s) failed.`));
      } else {
        resolve();
      }
    });
  });
}
