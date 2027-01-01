import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { SAMPLES } from "../src/samples";

const ready = async (page: Page) => {
  await page.waitForSelector("html[data-ready]");
  await expect(page.locator("#preview svg")).toBeVisible();
};
/** the page's small-screen layout shows one pane at a time */
const show = async (page: Page, view: "edit" | "view") => {
  const tab = page.locator(`#tabs button[data-view=${view}]`);
  if (await tab.isVisible()) await tab.click();
};
const box = async (page: Page, id: string) => {
  const b = await page.locator(`#preview g[data-id="${id}"]`).first().boundingBox();
  if (!b) throw new Error(`no box ${id}`);
  return b;
};
const dragBy = async (page: Page, id: string, dx: number, dy: number) => {
  const b = await box(page, id);
  const x = b.x + b.width / 2, y = b.y + b.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx / 2, y + dy / 2, { steps: 4 });
  await page.mouse.move(x + dx, y + dy, { steps: 4 });
  await page.mouse.up();
};

test("renders a sample of every diagram type", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/");
  await ready(page);
  for (const name of Object.keys(SAMPLES)) {
    await page.selectOption("#sample", name);
    await expect(page.locator("#error")).toBeHidden();
    const svg = await page.locator("#preview svg").first().evaluate((s) => s.outerHTML);
    expect(svg, name).toContain("<text");
    expect(await page.inputValue("#src"), name).toBe(SAMPLES[name]);
  }
  expect(errors).toEqual([]);
});

test("a bad diagram shows eel's message and keeps the last drawing", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  await show(page, "edit");
  await page.fill("#src", "erDiagram\n A ||--o{ B\n ???");
  await expect(page.locator("#error")).toBeVisible();
  await show(page, "view");
  await expect(page.locator("#preview svg")).toBeVisible();
});

for (const name of ["flowchart", "class", "state", "er"]) {
  test(`dragging a ${name} box moves it, and reset puts it back`, async ({ page, isMobile }) => {
    test.skip(!!isMobile, "mouse drag; the phone project checks layout only");
    await page.goto("/");
    await ready(page);
    await page.selectOption("#sample", name);
    const id = await page.locator("#preview g[data-id]:not(.relation):not(.edge)").first().getAttribute("data-id");
    const before = await box(page, id!);
    await expect(page.locator("#reset")).toBeDisabled();
    await dragBy(page, id!, 60, 40);
    const after = await box(page, id!);
    expect(after.x - before.x).toBeGreaterThan(30);
    expect(after.y - before.y).toBeGreaterThan(15);
    await expect(page.locator("#reset")).toBeEnabled();
    await page.click("#reset");
    const back = await box(page, id!);
    expect(Math.abs(back.x - before.x)).toBeLessThan(1);
    expect(Math.abs(back.y - before.y)).toBeLessThan(1);
  });
}

test("a link reproduces text, theme and dragged positions exactly", async ({ page, context, isMobile }) => {
  test.skip(!!isMobile, "mouse drag");
  await page.goto("/");
  await ready(page);
  await show(page, "edit");
  await page.fill("#src", "flowchart TD\n  A[One] --> B[Two]\n  B --> C[Three]\n");
  await page.selectOption("#theme", "midnight");
  await show(page, "view");
  await dragBy(page, "B", 90, 20);
  await page.waitForFunction(() => location.hash.startsWith("#v1="));
  await page.waitForTimeout(500);
  const url = page.url();
  const svg = await page.locator("#preview svg").evaluate((s) => s.outerHTML);
  expect(url).not.toContain("flowchart"); // compressed, not plain text

  const other = await context.newPage();
  await other.goto(url);
  await ready(other);
  expect(await other.inputValue("#src")).toBe("flowchart TD\n  A[One] --> B[Two]\n  B --> C[Three]\n");
  expect(await other.inputValue("#theme")).toBe("midnight");
  expect(await other.locator("#preview svg").evaluate((s) => s.outerHTML)).toBe(svg);
  await expect(other.locator("#reset")).toBeEnabled();
});

test("the line shape changes the drawing and travels in the link", async ({ page, context }) => {
  await page.goto("/");
  await ready(page);
  await show(page, "edit");
  await page.fill("#src", "flowchart TD\n  A --> B\n  A --> C\n");
  await show(page, "view");
  const drawing = () => page.locator("#preview svg").evaluate((s) => s.outerHTML);
  const straight = await drawing();
  await page.selectOption("#lines", "orthogonal");
  await expect.poll(drawing).not.toBe(straight);
  await page.waitForFunction(() => location.hash.startsWith("#v1="));
  await page.waitForTimeout(500);
  const svg = await drawing();

  const other = await context.newPage();
  await other.goto(page.url());
  await ready(other);
  expect(await other.inputValue("#lines")).toBe("orthogonal");
  expect(await other.locator("#preview svg").evaluate((s) => s.outerHTML)).toBe(svg);
});

test("copy link puts the page's address on the clipboard", async ({ page, context, browserName }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/");
  await ready(page);
  await page.click("#copy");
  await expect(page.locator("#toast")).toHaveText("Link copied");
  const clip = await page.evaluate(() => navigator.clipboard.readText());
  expect(clip).toBe(page.url());
  expect(clip).toContain("#v1=");
});

test("exports SVG, PNG and .excalidraw.svg", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  const get = async (btn: string) => {
    await page.click("#export summary");
    const [dl] = await Promise.all([page.waitForEvent("download"), page.click(btn)]);
    return dl;
  };
  const svg = await get("#x-svg");
  expect(svg.suggestedFilename()).toBe("diagram.svg");
  expect(readFileSync((await svg.path())!, "utf8")).toMatch(/^<svg/);
  const png = await get("#x-png");
  expect(png.suggestedFilename()).toBe("diagram.png");
  expect(readFileSync((await png.path())!).subarray(1, 4).toString()).toBe("PNG");
  const exc = await get("#x-exc");
  expect(exc.suggestedFilename()).toBe("diagram.excalidraw.svg");
  expect(readFileSync((await exc.path())!, "utf8")).toContain("excalidraw");
});

test("fits a phone: no sideways scroll", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  const over = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(over).toBeLessThanOrEqual(0);
});
