// PL6: the generated zod and valibot schemas give the server's verdict on every body in
// generated/corpus.json, which tests/differential.rs records from the fixture app.
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import * as v from "valibot";
import * as zod from "./generated/zod.ts";
import * as valibot from "./generated/valibot.ts";

// `body` is the JSON text sent to the server; the schemas see what JSON.parse makes of it.
type Entry = { schema: "CreateUser" | "Order" | "Patterns"; body: string; accept: boolean };

const corpus: Entry[] = JSON.parse(
	readFileSync(new URL("./generated/corpus.json", import.meta.url), "utf8"),
);

const verdicts = {
	zod: (e: Entry) => zod[e.schema].safeParse(JSON.parse(e.body)).success,
	valibot: (e: Entry) => v.safeParse(valibot[e.schema], JSON.parse(e.body)).success,
};

for (const [lib, verdict] of Object.entries(verdicts)) {
	test(`PL6 ${lib} agrees with the server`, () => {
		const mismatches = corpus
			.filter((e) => verdict(e) !== e.accept)
			.map((e) => `${e.schema} ${e.body}: server ${e.accept ? "accepts" : "rejects"}`);
		assert.deepEqual(mismatches, []);
	});
}

test("PL6 calibration: a schema that accepts everything is caught", () => {
	assert.ok(corpus.some((e) => !e.accept));
});
