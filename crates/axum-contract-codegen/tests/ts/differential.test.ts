// PL6: the generated zod and valibot schemas give the server's verdict on every body in
// generated/corpus.json, which tests/differential.rs records from the fixture app.
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import * as v from "valibot";
import * as zod from "./generated/zod.ts";
import * as valibot from "./generated/valibot.ts";

type Entry = { schema: "CreateUser" | "Order"; value: unknown; accept: boolean };

const corpus: Entry[] = JSON.parse(
	readFileSync(new URL("./generated/corpus.json", import.meta.url), "utf8"),
);

const verdicts = {
	zod: (e: Entry) => zod[e.schema].safeParse(e.value).success,
	valibot: (e: Entry) => v.safeParse(valibot[e.schema], e.value).success,
};

for (const [lib, verdict] of Object.entries(verdicts)) {
	test(`PL6 ${lib} agrees with the server`, () => {
		const mismatches = corpus
			.filter((e) => verdict(e) !== e.accept)
			.map((e) => `${e.schema} ${JSON.stringify(e.value)}: server ${e.accept ? "accepts" : "rejects"}`);
		assert.deepEqual(mismatches, []);
	});
}

test("PL6 calibration: a schema that accepts everything is caught", () => {
	assert.ok(corpus.some((e) => !e.accept));
});
