import { describe, expect, it } from "vitest";
import { blankEncryptedPrefixValues, encryptedPrefixError } from "./encryptedEnvValues";

describe("encryptedPrefixError", () => {
  it("matches the backend refusal for env and header values", () => {
    expect(encryptedPrefixError({ env: { PLAIN: "value", TOKEN: "enc:v1:AAAA" } })).toBe(
      "Env value for 'TOKEN' cannot start with 'enc:v1:'. That prefix is reserved for encrypted values.",
    );
    expect(encryptedPrefixError({ env: {}, headers: { "X-Key": "enc:v1:" } })).toBe(
      "Header value for 'X-Key' cannot start with 'enc:v1:'. That prefix is reserved for encrypted values.",
    );
  });

  it("accepts values that do not start with the prefix, and malformed fields", () => {
    expect(encryptedPrefixError({ env: { MENTION: "see enc:v1: later", NUMBER: 7 } })).toBeNull();
    expect(encryptedPrefixError({})).toBeNull();
    expect(encryptedPrefixError({ env: "enc:v1:AAAA", headers: ["enc:v1:AAAA"] })).toBeNull();
  });
});

describe("blankEncryptedPrefixValues", () => {
  it("clears prefixed values, keeps their keys, and leaves the input alone", () => {
    const input = {
      command: "npx",
      env: { TOKEN: "enc:v1:AAAA", REGION: "eu" },
      headers: { "X-Key": "enc:v1:", Accept: "a" },
    };
    const { config, clearedKeys } = blankEncryptedPrefixValues(input);
    expect(clearedKeys).toEqual(["TOKEN", "X-Key"]);
    expect(config).toEqual({
      command: "npx",
      env: { TOKEN: "", REGION: "eu" },
      headers: { "X-Key": "", Accept: "a" },
    });
    expect(input.env.TOKEN).toBe("enc:v1:AAAA");
  });

  it("returns the same config when nothing is prefixed", () => {
    const input = { command: "npx", env: { REGION: "eu" } };
    const result = blankEncryptedPrefixValues(input);
    expect(result.clearedKeys).toEqual([]);
    expect(result.config).toBe(input);
  });
});
