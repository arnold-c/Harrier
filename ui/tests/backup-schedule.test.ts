import { describe, expect, it } from "vitest";
import { CHOICES, FIELD_KEYS, choicesFor, describe as say, joinCron, splitCron } from "../src/lib/backup-schedule";

describe("backup schedules picked field by field", () => {
  it("splits and joins cron schedules, macros included", () => {
    expect(splitCron(" 0 3 * * 1-5 ")).toEqual({ minute: "0", hour: "3", day: "*", month: "*", weekday: "1-5" });
    expect(joinCron(splitCron("@weekly")!)).toBe("0 0 * * 0");
    expect(splitCron("0 3 * *")).toBeNull();
  });

  it("offers only values cron takes, each once", () => {
    const valid = /^(\*|\*\/\d+|\d+|\d+-\d+|\d+(,\d+)+)$/;
    for (const key of FIELD_KEYS) {
      const values = CHOICES[key].map((c) => c.value);
      expect(new Set(values).size).toBe(values.length);
      for (const v of values) expect(v).toMatch(valid);
    }
    expect(CHOICES.minute.some((c) => c.value === "59")).toBe(true);
    expect(CHOICES.hour.some((c) => c.value === "24")).toBe(false);
    expect(CHOICES.day.find((c) => c.value === "31")?.label).toBe("31st (months that have one)");
    expect(CHOICES.day.find((c) => c.value === "12")?.label).toBe("12th");
    expect(CHOICES.day.find((c) => c.value === "22")?.label).toBe("22nd");
  });

  it("keeps a value the lists don't offer as a custom choice", () => {
    expect(choicesFor("minute", "7")).toBe(CHOICES.minute);
    const custom = choicesFor("hour", "1-5/2");
    expect(custom[0]).toEqual({ value: "1-5/2", label: "Custom (1-5/2)" });
  });

  it("says the schedule in words", () => {
    expect(say("0 3 * * *")).toBe("Every day at 03:00");
    expect(say("30 22 * * 1-5")).toBe("On weekdays at 22:30");
    expect(say("0 3 * * 0")).toBe("On Sundays at 03:00");
    expect(say("0 3 1 * *")).toBe("On the 1st at 03:00");
    expect(say("0 3 1 * 1")).toBe("On the 1st or on Mondays at 03:00");
    expect(say("0 3 * 6 *")).toBe("Every day in June at 03:00");
    expect(say("*/15 * * * *")).toBe("Every 15 minutes");
    expect(say("* * * * *")).toBe("Every minute");
    expect(say("0 * * * *")).toBe("Every hour at :00");
    expect(say("15 */6 * * 0,6")).toBe("At weekends every 6 hours at :15");
    expect(say("1-5/2 3 * * *")).toBeNull();
  });
});
