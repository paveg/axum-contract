// Demo API that answers in the same RFC 9457 Problem Details shape
// axum-contract produces, so the generated TypeScript client can be
// exercised in the browser without running the Rust server.
interface Signup { email?: unknown; name?: unknown }

function problem(status: number, type: string, title: string, detail: string, errors?: unknown) {
  return new Response(JSON.stringify({ type, title, status, detail, ...(errors ? { errors } : {}) }, null, 2), {
    status,
    headers: { "content-type": "application/problem+json" },
  });
}

export default {
  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname !== "/api/signup" || request.method !== "POST") {
      return problem(404, "https://axum-contract.dev/problems/not-found", "Not found", "No such route");
    }
    let body: Signup;
    try { body = await request.json(); } catch {
      return problem(400, "https://axum-contract.dev/problems/malformed-json", "Malformed JSON", "Request body is not valid JSON");
    }
    const errors = [];
    if (typeof body.email !== "string" || !body.email.includes("@")) {
      errors.push({ pointer: "#/email", detail: "not a valid email: value is missing `@`" });
    }
    if (typeof body.name !== "string" || body.name.length < 1) {
      errors.push({ pointer: "#/name", detail: "length is lower than 1" });
    }
    if (errors.length > 0) {
      return problem(422, "https://axum-contract.dev/problems/validation-failed", "Request validation failed",
        `${errors.length} field(s) failed validation`, errors);
    }
    return Response.json({ ok: true, email: body.email, name: body.name });
  },
};
