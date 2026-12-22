'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const checker = require('./check-markdown-links.js');

function makeTempDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), 'md-links-'));
}

function writeFile(dir, name, content) {
  const filePath = path.join(dir, name);
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, content, 'utf8');
  return filePath;
}

function runChecker(dir) {
  if (typeof checker === 'function') {
    return checker(dir);
  }
  if (typeof checker.checkMarkdownLinks === 'function') {
    return checker.checkMarkdownLinks(dir);
  }
  if (typeof checker.checkLinks === 'function') {
    return checker.checkLinks(dir);
  }
  throw new Error('check-markdown-links.js does not export a callable checker');
}

test('passes when markdown links point to existing files', () => {
  const dir = makeTempDir();
  try {
    writeFile(dir, 'target.md', '# Target\n');
    writeFile(dir, 'index.md', '# Index\n\nSee [target](./target.md).\n');

    const result = runChecker(dir);
    assert.equal(result.ok, true);
    assert.deepEqual(result.errors, []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('reports broken relative links', () => {
  const dir = makeTempDir();
  try {
    writeFile(dir, 'index.md', '# Index\n\nSee [missing](./does-not-exist.md).\n');

    const result = runChecker(dir);
    assert.equal(result.ok, false);
    assert.ok(result.errors.length > 0);
    assert.match(result.errors.join('\n'), /does-not-exist\.md/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('validates anchor links against headings', () => {
  const dir = makeTempDir();
  try {
    writeFile(dir, 'index.md', '# Index\n\n## Section One\n\nSee [section](#section-one).\n');

    const result = runChecker(dir);
    assert.equal(result.ok, true);
    assert.deepEqual(result.errors, []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('reports broken anchor links', () => {
  const dir = makeTempDir();
  try {
    writeFile(dir, 'index.md', '# Index\n\nSee [missing](#no-such-heading).\n');

    const result = runChecker(dir);
    assert.equal(result.ok, false);
    assert.ok(result.errors.length > 0);
    assert.match(result.errors.join('\n'), /no-such-heading/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('ignores external links', () => {
  const dir = makeTempDir();
  try {
    writeFile(
      dir,
      'index.md',
      '# Index\n\nSee [external](https://example.com/does-not-exist).\n'
    );

    const result = runChecker(dir);
    assert.equal(result.ok, true);
    assert.deepEqual(result.errors, []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
