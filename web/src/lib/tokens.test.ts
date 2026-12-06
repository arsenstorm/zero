import { expect, test } from "bun:test";
import {
  compact,
  FILES,
  filesIn,
  kindOf,
  namedIn,
  nameOf,
  naming,
  removed,
  shifted,
  takes,
  tokenOf,
  typeOf,
  withFiles,
} from "./tokens";

test("an attachment's token names it by number", () => {
  expect(tokenOf(2)).toBe("[Image #2]");
  expect(tokenOf(1, "Video")).toBe("[Video #1]");
  expect(tokenOf(3, "File")).toBe("[File #3]");
  expect([
    ...namedIn("see [Image #2] and [Video #3] and [File #4], not [Image #x]"),
  ]).toEqual([2, 3, 4]);
});

test("sent, only the named attachments go, numbered from 1 in their order", () => {
  expect(compact("b [Image #3] a [Image #1]", 3)).toEqual({
    text: "b [Image #2] a [Image #1]",
    kept: [0, 2],
  });
  expect(compact("no token", 2)).toEqual({ text: "no token", kept: [] });
  // A number no attachment has stays as the words it is.
  expect(compact("[Image #9] [Image #2]", 2)).toEqual({
    text: "[Image #9] [Image #1]",
    kept: [1],
  });
});

test("words given back keep their images: tokens moved up, unnamed ones named", () => {
  expect(shifted("x [Image #1] [Video #2] [File #3]", 2)).toBe(
    "x [Image #3] [Video #4] [File #5]"
  );
  expect(naming("look", ["Image", "File"])).toBe("look [Image #1] [File #2]");
  expect(naming("look [Image #2]", ["Video", "Image"])).toBe(
    "look [Image #2] [Video #1]"
  );
  expect(naming("", ["Image"])).toBe("[Image #1]");
  expect(naming("as is", [])).toBe("as is");
});

test("an attachment removed takes its token and closes the numbers", () => {
  expect(removed("a [Image #1] b [Image #2] c [Image #3]", 2)).toBe(
    "a [Image #1] b c [Image #2]"
  );
  expect(removed("a [File #1] b [File #2]", 1)).toBe("a b [File #1]");
});

test("an image is one of the four types the agent takes as one; any other file is a file", () => {
  expect(kindOf("image/png")).toBe("Image");
  expect(kindOf("image/webp")).toBe("Image");
  expect(kindOf("video/mp4")).toBe("Video");
  expect(kindOf("image/heic")).toBe("Image");
  expect(kindOf("image/tiff")).toBe("Image");
  expect(kindOf("image/svg+xml")).toBe("File");
  expect(kindOf("application/pdf")).toBe("File");
  expect(kindOf("")).toBe("File");
});

test("files that aren't media are taken only with the switch on", () => {
  expect(FILES).toBe(true);
  expect(takes("image/png")).toBe(true);
  expect(takes("video/mp4")).toBe(true);
  expect(takes("application/pdf", false)).toBe(false);
  expect(takes("application/pdf", true)).toBe(true);
  expect(takes("", true)).toBe(true);
});

test("a kept file's name and type come back from its path", () => {
  expect(nameOf("/Users/a/.zero/uploads/k/0a1b2c3d-report.pdf")).toBe(
    "report.pdf"
  );
  expect(nameOf("/x/notes-0a1b2c3d.zip")).toBe("notes-0a1b2c3d.zip");
  expect(typeOf("report.PDF")).toBe("application/octet-stream");
  expect(typeOf("a.JPG")).toBe("image/jpeg");
  expect(typeOf("clip.mov")).toBe("video/mp4");
  expect(typeOf("scan.tif")).toBe("image/tiff");
  expect(typeOf("photo.HEIC")).toBe("image/heic");
  expect(typeOf("logo.svg")).toBe("application/octet-stream");
  expect(kindOf(typeOf(nameOf("/u/0a1b2c3d-shot.png")))).toBe("Image");
});

test("an answer's files go as their paths after its words, and come back as tiles", () => {
  const paths = ["/u/1a2b3c4d-shot.png", "/u/9f8e7d6c-notes.txt"];
  const sent = withFiles("Use this one", paths);
  expect(sent).toBe(
    "Use this one\n[Image #1: /u/1a2b3c4d-shot.png] [File #2: /u/9f8e7d6c-notes.txt]"
  );
  expect(filesIn(`Something else: ${sent}`)).toEqual({
    text: "Something else: Use this one",
    paths,
  });
  // Files alone: the option's label without its colon.
  expect(
    filesIn(`Something else: ${withFiles("", paths.slice(0, 1))}`)
  ).toEqual({
    text: "Something else",
    paths: paths.slice(0, 1),
  });
  expect(withFiles("Words only", [])).toBe("Words only");
  // A message's own tokens and words that only look like one stay as they are.
  expect(filesIn("See [Image #1] and [File #2: notes]").paths).toEqual([]);
});
