import { expect, test } from '@playwright/test';

// index.html carries plain text and links outside the app's mount element, for readers and
// crawlers that do not run the app. The app must still fill a wide window as before.

test.describe('without JavaScript', () => {
  test.use({ javaScriptEnabled: false });

  test('the home page has a heading, a description and working links to the site pages', { tag: '@deploy' }, async ({ page, request }) => {
    await page.goto('/');
    await expect(page.locator('h1')).toHaveCount(1);
    await expect(page.locator('h1')).toContainText('Nestbolt');
    // LightBurn project nesting is a preview feature wherever the text mentions it.
    await expect(page.locator('.about')).toContainText('LightBurn project nesting is a preview feature');
    const words = (await page.locator('.about').innerText()).split(/\s+/).filter(Boolean).length;
    expect(words).toBeGreaterThanOrEqual(120);
    const hrefs = await page.locator('.about a').evaluateAll((links) => links.map((a) => a.getAttribute('href') ?? ''));
    const local = hrefs.filter((href) => href.startsWith('./'));
    expect(local.length).toBeGreaterThanOrEqual(5);
    for (const href of local) {
      const response = await request.get(href);
      expect(response.ok(), href).toBe(true);
      // The preview server answers unknown paths with the app itself, so check it is a different page.
      expect(await response.text(), href).not.toContain('<div id="app">');
    }
  });

  test('a wide window shows the text, not the loading skeleton, and scrolls to the links', async ({ page }) => {
    // Short enough that the last link starts below the window, wide enough for the app's scroll lock.
    await page.setViewportSize({ width: 1280, height: 360 });
    await page.goto('/');
    await expect(page.locator('.boot')).toBeHidden();
    await expect(page.locator('.about h1')).toBeInViewport();
    const last = page.locator('.about nav li').last();
    await expect(last).not.toBeInViewport();
    await page.mouse.move(640, 180);
    await page.mouse.wheel(0, 2000);
    await expect(last).toBeInViewport();
  });
});

test.describe('without JavaScript, in a dark colour scheme', () => {
  test.use({ javaScriptEnabled: false, colorScheme: 'dark' });

  test('the page is dark too, so the light text stays readable', async ({ page }) => {
    await page.goto('/');
    expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).toBe('rgb(21, 24, 28)');
    expect(await page.evaluate(() => getComputedStyle(document.body).color)).toBe('rgb(230, 232, 235)');
  });
});

test('the app still fills a wide window, with the text in the page but out of sight', { tag: '@deploy' }, async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
  await expect(page.locator('.about h1')).toHaveCount(1);
  await expect(page.locator('.about')).toBeHidden();
  const app = (await page.locator('.app').boundingBox())!;
  expect([app.y, app.height]).toEqual([0, 800]);
  // That text has these two links as well, so the app needs its own.
  for (const [name, address] of [['Privacy', 'https://github.com/skulitom/Nestbolt/blob/main/docs/PRIVACY.md'], ['Source code', 'https://github.com/skulitom/Nestbolt']]) {
    const link = page.locator('.app').getByRole('link', { name, exact: true });
    await expect(link).toBeInViewport();
    await expect(link).toHaveAttribute('href', address);
    await expect(link).toHaveAttribute('target', '_blank');
  }
});

// The wheel does not move the page in a wide window, so it cannot bring back a header that has slid out.
test('nothing slides the app out of a wide window', async ({ page }) => {
  const top = () => page.locator('.app').evaluate((app) => app.getBoundingClientRect().top);
  await page.setViewportSize({ width: 861, height: 768 });
  await page.goto('/');
  await page.locator('footer a').last().focus();
  await page.keyboard.press('Tab');
  expect.soft(await page.evaluate(() => !!document.activeElement?.closest('.about')), 'Tab goes on to a link out of sight').toBe(false);
  expect.soft(await top(), 'after Tab').toBe(0);
  await page.evaluate(() => {
    document.body.scrollTop = 0;
    document.querySelector('.about a')!.scrollIntoView();
    document.body.scrollTop = 9999;
    scrollTo(0, 9999);
  });
  expect.soft(await top(), 'after a script').toBe(0);
});

test('a link to words in the text opens a wide window on the app', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/#:~:text=never%20uploads%20your%20files');
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
  // The browser goes to the words when the page has loaded.
  await page.waitForTimeout(500);
  await expect(page.locator('.app header h1')).toBeInViewport();
});

test('a narrow window scrolls to the text, and Tab goes on to its links', async ({ page }) => {
  // Short enough that the last link is still below the window when the first has the focus.
  await page.setViewportSize({ width: 860, height: 300 });
  await page.goto('/');
  await page.locator('footer a').last().focus();
  await page.keyboard.press('Tab');
  await expect(page.locator('.about a').first()).toBeFocused();
  await expect(page.locator('.about a').first()).toBeInViewport();
  const last = page.locator('.about a').last();
  await expect(last).not.toBeInViewport();
  await page.mouse.move(430, 150);
  await page.mouse.wheel(0, 5000);
  await expect(last).toBeInViewport();
  // Made wide from down there, the window shows the app from its top.
  await page.setViewportSize({ width: 1280, height: 768 });
  await expect(page.locator('.app header h1')).toBeInViewport();
});

test('sheet settings and the remnant picker fit a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  await page.goto('/');
  const sheet = page.locator('.sheet-row').first();
  await sheet.locator('summary').click();
  const right = await sheet.getByLabel('Remnant outline for sheet size 1').evaluate(el => el.getBoundingClientRect().right);
  expect(right).toBeLessThanOrEqual(await sheet.evaluate(el => el.getBoundingClientRect().right));
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});

test('the offline download leaves an unsaved job open even if GitHub returns a page', async ({ page, context }) => {
  const url = 'https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html';
  const requests: string[] = [];
  await context.route(url, (route) => {
    requests.push(route.request().headers().referer ?? '');
    return route.fulfill({ status: 503, contentType: 'text/plain', body: 'Try again later' });
  });
  await page.goto('/');
  await page.getByLabel('Project name').fill('Friday brackets');
  const link = page.getByRole('link', { name: 'Download offline app (HTML)' });
  await expect(link).toBeInViewport();
  await expect(link).toHaveAttribute('href', url);
  expect(requests).toEqual([]);
  const [other] = await Promise.all([context.waitForEvent('page'), link.click()]);
  await expect(other.locator('body')).toContainText('Try again later');
  expect(requests).toEqual(['']);
  await expect(page.getByLabel('Project name')).toHaveValue('Friday brackets');
});

test('a wide window where the app cannot start still leads to the text', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  // The app's script does not load, but its styles do.
  await page.route('**/assets/*.js', (route) => route.abort());
  await page.goto('/');
  await page.keyboard.press('Tab');
  await expect(page.locator('.about a').first()).toBeFocused();
  await expect(page.locator('.about a').first()).toBeInViewport();
  // Nothing of the app loads.
  await page.route('**/assets/**', (route) => route.abort());
  await page.goto('/');
  const last = page.locator('.about a').last();
  await expect(last).not.toBeInViewport();
  await page.mouse.move(640, 400);
  await page.mouse.wheel(0, 5000);
  await expect(last).toBeInViewport();
});
