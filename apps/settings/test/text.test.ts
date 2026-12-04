import { describe, expect, it } from "vitest";
import { layoutText, LINE_HEIGHT, wrapText } from "../src/screenshot/text";

// Every character is 10 px wide.
const measure = (s: string) => s.length * 10;

describe("wrapText", () => {
  it("auto_width_breaks_only_at_enter", () => {
    expect(wrapText("one two three\nfour", undefined, measure)).toEqual(["one two three", "four"]);
  });

  it("a_trailing_enter_starts_an_empty_line", () => {
    expect(wrapText("hi\n", undefined, measure)).toEqual(["hi", ""]);
    expect(wrapText("", 100, measure)).toEqual([""]);
  });

  it("fixed_width_wraps_between_words_and_trailing_spaces_hang", () => {
    // "one two " fits as "one two" (70 px) in 80; "three" goes on the next line.
    expect(wrapText("one two three", 80, measure)).toEqual(["one two ", "three"]);
    // Exactly the width still fits.
    expect(wrapText("one two", 70, measure)).toEqual(["one two"]);
  });

  it("fixed_width_keeps_enters_and_wraps_each_paragraph", () => {
    expect(wrapText("aa bb cc\ndd", 50, measure)).toEqual(["aa bb ", "cc", "dd"]);
  });

  it("a_word_wider_than_the_box_breaks_between_letters", () => {
    expect(wrapText("abcdefgh ij", 30, measure)).toEqual(["abc", "def", "gh ", "ij"]);
  });

  it("a_box_narrower_than_one_letter_still_puts_one_letter_per_line", () => {
    expect(wrapText("abc", 5, measure)).toEqual(["a", "b", "c"]);
  });
});

describe("layoutText", () => {
  const mark = (text: string, width?: number) => ({ id: "t", kind: "text" as const, at: { x: 5, y: 7 }, text, width, color: "red" as const });

  it("auto_width_is_the_longest_line_and_one_line_height_per_line", () => {
    const { lines, box } = layoutText(mark("ab\nabcd\n"), 20, measure);
    expect(lines).toEqual(["ab", "abcd", ""]);
    expect(box).toEqual({ x: 5, y: 7, w: 40, h: 3 * 20 * LINE_HEIGHT });
  });

  it("fixed_width_box_keeps_its_width_and_grows_and_shrinks_with_its_lines", () => {
    expect(layoutText(mark("one two", 80), 20, measure).box).toEqual({ x: 5, y: 7, w: 80, h: 20 * LINE_HEIGHT });
    expect(layoutText(mark("one two three", 80), 20, measure).box.h).toBe(2 * 20 * LINE_HEIGHT);
  });
});
