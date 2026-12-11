// The rules of the claims bot, with no GitHub calls in them: what a comment asks for,
// which issues a pull request says it fixes, which board column an issue belongs in,
// whether a claim may be taken or dropped, and when a claim past its plan gets a reminder
// or is released. Time is passed in, so the tests can say what "now" is.

'use strict';

const STATUS = Object.freeze({
  BACKLOG: 'Backlog',
  NEXT: 'Next',
  IN_PROGRESS: 'In progress',
  IN_REVIEW: 'In review',
  DONE: 'Done',
});

const LABELS = Object.freeze({
  URGENT: 'priority: urgent',
  HIGH: 'priority: high',
  GOOD_FIRST: 'good first issue',
  HELP_WANTED: 'help wanted',
  NEEDS_DECISION: 'needs decision',
  LONG_CLAIM: 'long claim',
});

// A person who is not a maintainer holds at most this many open issues at once, so
// that no one locks up the issues meant for newcomers; with an AI assistant a few at a
// time is a normal pace.
const CLAIM_LIMIT = 5;

// A pull request by someone without write access claims at most this many issues; the
// rest of its references are read as mentions, so one stranger's pull request cannot
// lock up a whole list of issues. Maintainers' pull requests are not capped: a
// step-by-step pull request may close many issues.
const MAX_REFS_PER_PR = 5;

// A claim by someone without write access is planned for at most this long; work that
// needs more gets the label `long claim` from a maintainer.
const MAX_ESTIMATE_DAYS = 42;

// The dependencies read from one issue's text; more than this is not a real list.
const MAX_DEPENDENCIES = 20;

// A pull request by someone without write access that changes this many lines or more
// (additions plus deletions) and links no issue gets one reminder to link one. Below
// that, a change is usually small enough to review without an issue.
const BIG_PR_LINES = 300;

const DAY_MS = 24 * 60 * 60 * 1000;
// A claim lasts until its plan's date. On that day the daily pass reminds the person
// once; without word from them it is released this many days later. Any comment from
// them on the issue keeps it this many days from that comment.
const GRACE_DAYS = 3;
// The least notice between the reminder and a release, also when the bot meets a claim
// whose plan's date is long past. Days are counted as calendar days (UTC), so a
// schedule that runs a few minutes earlier or later does not shorten them.
const MIN_NOTICE_DAYS = 3;
// A maintainer who assigns someone by hand gives no plan; the claim is planned for this
// long from the assignment.
const HAND_PLAN_DAYS = 14;

// The lines of a Markdown text that a person wrote as their own words: HTML comments,
// fenced code blocks and quoted lines (a reply that quotes "/take" or "Fixes #3") are
// left out.
function ownLines(body) {
  const text = String(body || '')
    .replace(/\r\n?/g, '\n')
    .replace(/<!--[\s\S]*?-->/g, '');
  const lines = [];
  let fence = null;
  for (const line of text.split('\n')) {
    const trimmed = line.trim();
    const opener = /^(`{3,}|~{3,})/.exec(trimmed);
    if (fence) {
      const closes =
        opener &&
        opener[1][0] === fence[0] &&
        opener[1].length >= fence.length &&
        trimmed.slice(opener[1].length).trim() === '';
      if (closes) fence = null;
      continue;
    }
    if (opener) {
      fence = opener[1];
      continue;
    }
    if (trimmed.startsWith('>')) continue;
    lines.push(line);
  }
  return lines;
}

// How long someone expects to need: "3d", "2w", "10 days", "1 week", or a number alone
// for days. Returns { days, text } with `text` short ("10d", "2w"), or { error: true }.
function parseEstimate(text) {
  const match = /^(\d{1,3})\s*(d|days?|w|weeks?)?\.?$/i.exec(String(text).trim());
  if (!match || Number(match[1]) === 0) return { error: true };
  const count = Number(match[1]);
  const weeks = Boolean(match[2]) && match[2][0].toLowerCase() === 'w';
  return { days: weeks ? count * 7 : count, text: `${count}${weeks ? 'w' : 'd'}` };
}

// { command: 'take', estimate }, { command: 'drop' } or null. The command is a line of
// its own, so a sentence that mentions /take in passing does nothing. `estimate` is
// null when none is given, else what parseEstimate makes of the rest of the line.
function parseCommand(body) {
  for (const line of ownLines(body)) {
    const trimmed = line.trim();
    if (/^\/drop$/i.test(trimmed)) return { command: 'drop' };
    const take = /^\/take(?:\s+(.*))?$/i.exec(trimmed);
    if (take) return { command: 'take', estimate: take[1] === undefined ? null : parseEstimate(take[1]) };
  }
  return null;
}

// The day a plan made at `fromMs` runs out, as "2026-12-24".
function estimateUntil(estimate, fromMs) {
  return new Date(fromMs + estimate.days * DAY_MS).toISOString().slice(0, 10);
}

// "2w (until 2026-12-24)": the planned time as the board shows it.
function estimateLabel(estimate, fromMs) {
  return `${estimate.text} (until ${estimateUntil(estimate, fromMs)})`;
}

// GitHub's closing keywords, in every form GitHub itself accepts, then "#N" or
// "owner/repo#N". GitHub links these only for pull requests into the default branch,
// so the bot reads them itself and works the same for any base branch.
const REFERENCE =
  /(?<![\w/-])(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)(?::\s*|\s+)(?:([\w.-]+\/[\w.-]+))?#(\d+)(?!\w)/gi;

// The issue numbers of this repository that a pull request body says it fixes, in the
// order they first appear, each once. References to other repositories are ignored.
function parseRefs(body, repoFullName) {
  const text = ownLines(body)
    .join('\n')
    .replace(/`[^`\n]*`/g, '');
  const numbers = new Set();
  for (const match of text.matchAll(REFERENCE)) {
    if (match[1] && match[1].toLowerCase() !== String(repoFullName).toLowerCase()) continue;
    const number = Number(match[2]);
    if (number > 0) numbers.add(number);
  }
  return [...numbers];
}

// The issues a pull request counts for: all it says it fixes when its author maintains
// the repository, otherwise the first few.
function prRefs(body, repoFullName, byMaintainer = false) {
  const refs = parseRefs(body, repoFullName);
  return byMaintainer ? refs : refs.slice(0, MAX_REFS_PER_PR);
}

// Whether a pull request is big enough to ask for an issue and links none: `lines` is its
// additions plus deletions (null when the event does not say), `refs` the issues it
// counts for. Who wrote it is not decided here.
function isBigWithoutIssue(lines, refs) {
  return lines !== null && lines >= BIG_PR_LINES && refs.length === 0;
}

// The open pull requests that put an issue In review: those whose author holds the
// issue. A pull request for an issue that someone else holds, or that its author may
// not claim, does not move the issue.
function reviewingPrs(prs, assignees) {
  return prs.filter((pr) => assignees.some((a) => sameLogin(a, pr.author)));
}

// The issues of this repository that an issue says it waits for, from its
// "## Dependencies" section: lines that start with "Depends on" or "After", such as
// "Depends on: #14, #369." or "After #633." Only the part before a parenthesis counts,
// so "After #12 (the reader thread, in #9)" waits for #12 alone. "Part of #N" names the
// parent, not a dependency.
function parseDependencies(body, repoFullName) {
  const numbers = new Set();
  let inSection = false;
  for (const line of ownLines(body)) {
    const heading = /^\s*#{1,6}\s+(.*?)\s*#*\s*$/.exec(line);
    if (heading) {
      inSection = /^dependencies$/i.test(heading[1]);
      continue;
    }
    if (!inSection) continue;
    const match = /^\s*(?:[-*]\s+)?(?:depends\s+on|after)\b:?(.*)$/i.exec(line);
    if (!match) continue;
    const text = match[1].split('(')[0];
    for (const ref of text.matchAll(/(?<![\w/-])(?:([\w.-]+\/[\w.-]+))?#(\d+)(?!\w)/g)) {
      if (ref[1] && ref[1].toLowerCase() !== String(repoFullName).toLowerCase()) continue;
      const number = Number(ref[2]);
      if (number > 0) numbers.add(number);
    }
  }
  return [...numbers].slice(0, MAX_DEPENDENCIES);
}

function hasLabel(labels, name) {
  return labels.some((label) => label.toLowerCase() === name);
}

// Ready to start: nothing left to decide, not a parent whose parts are still open
// (those parts are what gets taken), and nothing it depends on still open.
function isReady(labels, openSubIssueCount, openDependencyCount = 0) {
  return !hasLabel(labels, LABELS.NEEDS_DECISION) && openSubIssueCount === 0 && openDependencyCount === 0;
}

// The one rule for the board's Status, used by every event and by the daily pass.
// Next is the list of what should be taken next, set by labels: a priority label, or a
// label that offers the issue to contributors on an issue planned for the coming release
// (a milestone whose title starts with "After" is not).
function computeStatus({ closed, hasOpenPr, assignees, labels, milestone = null, openSubIssueCount, openDependencyCount = 0 }) {
  if (closed) return STATUS.DONE;
  if (hasOpenPr) return STATUS.IN_REVIEW;
  if (assignees.length > 0) return STATUS.IN_PROGRESS;
  const prioritized = hasLabel(labels, LABELS.URGENT) || hasLabel(labels, LABELS.HIGH);
  const offered = (hasLabel(labels, LABELS.GOOD_FIRST) || hasLabel(labels, LABELS.HELP_WANTED)) && isPlannedSoon(milestone);
  if ((prioritized || offered) && isReady(labels, openSubIssueCount, openDependencyCount)) return STATUS.NEXT;
  return STATUS.BACKLOG;
}

// Whether a milestone is the coming release: set, and not a later one named "After ...".
function isPlannedSoon(milestone) {
  return typeof milestone === 'string' && milestone !== '' && !/^after\b/i.test(milestone.trim());
}

function sameLogin(a, b) {
  return String(a).toLowerCase() === String(b).toLowerCase();
}

// What a claim does, by "/take" or by a pull request. `openAssigned` lists the
// claimant's other open issues; it is only looked at for people who are not
// maintainers. `otherPrs` are the numbers of open pull requests by other people that
// say they fix the issue: the first pull request wins. `openDependencies` are the issues
// it still waits for: others may take it once they are closed; a maintainer, who
// decides the order, may take it now and is told what it waits for. `estimate` is from
// parseCommand: required for people without write access, at most six weeks for them,
// and a renewal with one replaces the old one. A pull request claims without one
// (`needsEstimate` false).
function decideTake({
  login,
  closed,
  assignees,
  labels,
  openSubIssues,
  isMaintainer,
  openAssigned,
  otherPrs = [],
  openDependencies = [],
  estimate = null,
  needsEstimate = true,
}) {
  if (closed) return { action: 'refuse', reason: 'closed' };
  const estimateProblem = () => {
    if (estimate && estimate.error) return 'bad-estimate';
    if (isMaintainer || !needsEstimate) return null;
    if (!estimate) return 'no-estimate';
    return estimate.days > MAX_ESTIMATE_DAYS ? 'too-long' : null;
  };
  if (assignees.some((a) => sameLogin(a, login))) {
    // A renewal keeps the old estimate when it gives none.
    if (estimate) {
      const problem = estimateProblem();
      if (problem) return { action: 'refuse', reason: problem };
    }
    return { action: 'renew', estimate };
  }
  if (assignees.length > 0) return { action: 'refuse', reason: 'taken', holders: assignees };
  if (otherPrs.length > 0) return { action: 'refuse', reason: 'pr-open', prs: otherPrs };
  if (hasLabel(labels, LABELS.NEEDS_DECISION)) return { action: 'refuse', reason: 'needs-decision' };
  if (openSubIssues.length > 0) return { action: 'refuse', reason: 'parent' };
  if (openDependencies.length > 0 && !isMaintainer) {
    return { action: 'refuse', reason: 'depends', dependencies: openDependencies };
  }
  if (!isMaintainer && openAssigned.length >= CLAIM_LIMIT) {
    return { action: 'refuse', reason: 'limit', others: openAssigned };
  }
  const problem = estimateProblem();
  if (problem) return { action: 'refuse', reason: problem };
  return { action: 'assign', estimate, waitsFor: openDependencies };
}

// What "/drop" does. The assignee gives back their own claim; a maintainer may free
// the issue from whoever holds it.
function decideDrop({ login, closed, assignees, isMaintainer }) {
  if (closed) return { action: 'refuse', reason: 'closed' };
  if (assignees.length === 0) return { action: 'refuse', reason: 'nobody' };
  const own = assignees.find((a) => sameLogin(a, login));
  if (own) return { action: 'drop', logins: [own], self: true };
  if (isMaintainer) return { action: 'drop', logins: [...assignees], self: false };
  return { action: 'refuse', reason: 'not-yours' };
}

function toMs(value) {
  if (value === null || value === undefined) return null;
  const ms = typeof value === 'number' ? value : Date.parse(value);
  return Number.isFinite(ms) ? ms : null;
}

function latest(values) {
  const ms = values.map(toMs).filter((v) => v !== null);
  return ms.length ? Math.max(...ms) : null;
}

// The calendar day (UTC) of a time in milliseconds, as a whole number, and back as
// "2026-12-24".
function utcDay(ms) {
  return Math.floor(ms / DAY_MS);
}

function dayString(day) {
  return new Date(day * DAY_MS).toISOString().slice(0, 10);
}

// The day a claim planned until `untilMs` becomes free when there is no word from its
// holder: GRACE_DAYS after the plan's date, as "2026-12-27".
function releaseDate(untilMs) {
  return dayString(utcDay(untilMs) + GRACE_DAYS);
}

// What the daily pass does with one assignee who is not a maintainer: "keep", "remind"
// or "release". The label `long claim` and an open pull request of theirs for the issue,
// a draft too, keep the claim with no dates read. Otherwise the claim is due on its
// plan's date (`planUntil`). A claim without one is planned for HAND_PLAN_DAYS from its
// assignment (`claimedAt`) when someone else assigned the person by hand
// (`assignedByHand`); otherwise (a claim by a pull request that was then closed without
// a merge) it is due from its assignment, which the open pull request no longer covers.
// `planned` in the answer is false only in that last case. From the day it is due,
// the pass reminds once; a reminder counts only when it was posted on or after that day
// and during this claim, so a new plan gets a new reminder. The release comes
// MIN_NOTICE_DAYS after the reminder at the earliest, and GRACE_DAYS after the person's
// latest comment on the issue at the earliest. `releaseDay` is the earliest day of the
// release, as utcDay.
function decideExpiry({
  now,
  labels = [],
  hasOpenPr,
  claimedAt = null,
  planUntil = null,
  assignedByHand = false,
  commentTimes = [],
  lastReminderAt = null,
}) {
  if (hasLabel(labels, LABELS.LONG_CLAIM)) return { action: 'keep', reason: 'long-claim' };
  if (hasOpenPr) return { action: 'keep', reason: 'open-pr' };
  const plan = toMs(planUntil);
  const claimed = toMs(claimedAt);
  const planned = plan !== null || (claimed !== null && assignedByHand);
  const due = plan !== null ? plan : claimed !== null && assignedByHand ? claimed + HAND_PLAN_DAYS * DAY_MS : claimed;
  if (due === null) return { action: 'keep', reason: 'unknown' };
  const today = utcDay(toMs(now));
  const dueDay = utcDay(due);
  if (today < dueDay) return { action: 'keep', reason: 'planned', dueDay, planned };
  const life = latest(commentTimes || []);
  const lifeEnd = life === null ? -Infinity : utcDay(life) + GRACE_DAYS;
  const reminder = toMs(lastReminderAt);
  const reminded = reminder !== null && utcDay(reminder) >= dueDay && (claimed === null || reminder >= claimed);
  if (!reminded) {
    return { action: 'remind', dueDay, planned, releaseDay: Math.max(today + MIN_NOTICE_DAYS, lifeEnd) };
  }
  const releaseDay = Math.max(utcDay(reminder) + MIN_NOTICE_DAYS, lifeEnd);
  if (today >= releaseDay) return { action: 'release', dueDay, planned };
  return { action: 'keep', reason: 'reminded', dueDay, planned, releaseDay };
}

module.exports = {
  STATUS,
  LABELS,
  CLAIM_LIMIT,
  MAX_REFS_PER_PR,
  MAX_ESTIMATE_DAYS,
  MAX_DEPENDENCIES,
  BIG_PR_LINES,
  parseEstimate,
  estimateLabel,
  estimateUntil,
  GRACE_DAYS,
  MIN_NOTICE_DAYS,
  HAND_PLAN_DAYS,
  DAY_MS,
  ownLines,
  parseCommand,
  parseRefs,
  parseDependencies,
  prRefs,
  isBigWithoutIssue,
  reviewingPrs,
  isReady,
  computeStatus,
  decideTake,
  decideDrop,
  decideExpiry,
  sameLogin,
  toMs,
  utcDay,
  dayString,
  releaseDate,
};
