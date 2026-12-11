// The bot's replies. Each one says what happened and what happens next. They name
// people by login and issues by number only: titles and comment text are never copied
// into a reply, so nothing a stranger wrote is posted again under the bot's name.

'use strict';

const { CLAIM_LIMIT, GRACE_DAYS, MAX_ESTIMATE_DAYS, HAND_PLAN_DAYS } = require('./rules.js');

const BOARD_URL = 'https://github.com/orgs/prostir-app/projects/1';

// A hidden marker in each reminder on a plan's date, so the daily pass can tell that one
// was already posted for this assignee and this plan. The reminders of the earlier rule
// (after 10 days without activity) carried "reminder for"; this marker differs, so they
// do not count, and every claim gets a reminder of this kind before a release.
function reminderMarker(login) {
  return `<!-- prostir-claims: plan reminder for ${login.toLowerCase()} -->`;
}

// The note on a pull request about the issues it did not claim, posted once per pull
// request so that later edits do not repeat it.
const PR_NOTE_MARKER = '<!-- prostir-claims: not claimed -->';

// The note on a big pull request that links no issue, posted once per pull request.
const PR_NO_ISSUE_MARKER = '<!-- prostir-claims: no issue linked -->';

// The planned time of a claim, kept in the bot's reply to "/take" so that the daily pass
// can read it back: the number of days and the short form the person gave.
function estimateMarker(login, estimate) {
  return `<!-- prostir-claims: estimate for ${login.toLowerCase()}: ${estimate.days} days, ${estimate.text} -->`;
}

// { days, text } from a comment of the bot for this person, or null.
function readEstimate(body, login) {
  const pattern = /<!-- prostir-claims: estimate for (\S+): (\d+) days, (\d+[dw]) -->/g;
  let found = null;
  for (const match of String(body).matchAll(pattern)) {
    if (match[1] === login.toLowerCase()) found = { days: Number(match[2]), text: match[3] };
  }
  return found;
}

// "2 weeks", "1 day": the short form in words.
function estimateWords(text) {
  const count = Number(text.slice(0, -1));
  const unit = text.endsWith('w') ? 'week' : 'day';
  return `${count} ${unit}${count === 1 ? '' : 's'}`;
}

const ESTIMATE_FORMAT =
  'say on the same line roughly how long you expect to need, for example `/take 3d`, ' +
  '`/take 2w` or `/take 10 days` (a number alone means days)';

function marker(login, estimate) {
  return estimate ? `${estimateMarker(login, estimate)}\n` : '';
}

function mention(login) {
  return `@${login}`;
}

function list(logins) {
  return logins.map(mention).join(', ');
}

// What keeps a claim, for people whose claims can end. `free` says when it becomes free
// ("on 2026-12-27"); `plan` is "a new plan", or "a plan" for a claim without one.
const keepRule = (issue, free, plan = 'a new plan', example = '') =>
  `It becomes free ${free}; a comment here moves that to ${GRACE_DAYS} days after the ` +
  `comment, and \`/take\` with a new time${example} sets ${plan}. An open pull request that ` +
  `says "Fixes #${issue}", even a draft, keeps it while it is open.`;

const EXAMPLE = ', for example `/take 3d`,';

const PR_REASONS = {
  taken: 'someone else is working on it.',
  'pr-open': 'another pull request already says it fixes it.',
  'needs-decision': 'it still needs a decision.',
  parent: 'it is split into sub-issues; refer to one of those instead.',
  limit: `you already hold ${CLAIM_LIMIT} open issues in this repository, the limit for new contributors.`,
  depends: 'it waits for issues that are still open.',
  failed: 'GitHub did not accept the assignment; a maintainer can assign it by hand.',
};

const texts = {
  // `waitsFor` lists what the issue still waits for, when a maintainer takes it anyway;
  // `estimate` and `until` ("2026-12-24") are the planned time, when one was given.
  // `releaseOn` is the day the claim becomes free, or '' for a claim that does not
  // expire (people with write access).
  taken: (login, issue, waitsFor = [], estimate = null, until = '', releaseOn = '') =>
    marker(login, estimate) +
    `${mention(login)}, this issue is yours now` +
    (estimate ? `, planned for about ${estimateWords(estimate.text)} (until ${until})` : '') +
    `. ${releaseOn ? `${keepRule(issue, `on ${releaseOn}`)} ` : ''}To give it back, comment /drop.` +
    (waitsFor.length > 0 ? ` Note that it still waits for ${waitsFor.join(', ')} to be closed.` : ''),

  no_estimate: (login, unreadable) =>
    `${mention(login)}, ${unreadable ? 'the time after /take could not be read, so ' : ''}the ` +
    `issue is not assigned yet. Please ${ESTIMATE_FORMAT}. Then it is yours.`,

  too_long: (login) =>
    `${mention(login)}, a claim can be planned for at most ${MAX_ESTIMATE_DAYS / 7} weeks, so ` +
    `the issue is not assigned. Take it for ${MAX_ESTIMATE_DAYS / 7} weeks or less, or ask a ` +
    `maintainer here: for work that needs longer, they can add the label "long claim".`,

  // `dependencies` are up to five open ones, `free` those of them nobody holds.
  depends: (login, dependencies, more, free) =>
    `${mention(login)}, this issue waits for ${dependencies.join(', ')}` +
    (more > 0 ? ` and ${more} more` : '') +
    ` to be closed, so it cannot be taken yet. Once ${dependencies.length + more > 1 ? 'they are' : 'it is'} ` +
    `closed, comment /take again.` +
    (free.length > 0
      ? ` ${free.join(', ')} ${free.length > 1 ? 'are' : 'is'} free: you could take ${free.length > 1 ? 'one of those' : 'that one'} first.`
      : ''),

  // With a new plan, `estimate`, `until` and `releaseOn` as for `taken`. Without one,
  // `current` is the plan that stays: { planned, until }, `planned` false for a claim
  // without a plan (a pull request's claim after that pull request was closed).
  // `expires` is false for people with write access.
  renewed: (login, issue, { estimate = null, until = '', releaseOn = '', current = null, expires = true } = {}) =>
    marker(login, estimate) +
    `${mention(login)}, your claim is renewed` +
    (estimate ? `, now planned for about ${estimateWords(estimate.text)} (until ${until}).` : '.') +
    (!expires
      ? ''
      : estimate
        ? ` ${keepRule(issue, `on ${releaseOn}`)}`
        : current && current.planned
          ? ` The plan stays as it was, until ${current.until}. ` +
            keepRule(issue, `${GRACE_DAYS} days after that date at the earliest`)
          : ` It has no plan. ${keepRule(issue, `${GRACE_DAYS} days after the bot's reminder at the earliest`, 'a plan', EXAMPLE)}`),

  closed: (login) =>
    `${mention(login)}, this issue is closed, so there is nothing to take or drop here. ` +
    `Open issues ready to start are in the Next column: ${BOARD_URL}`,

  // The holders are named without "@", so a refused claim does not notify them.
  taken_by_other: (login, holders) =>
    `${mention(login)}, ${holders.join(', ')} ${holders.length > 1 ? 'are' : 'is'} already ` +
    `working on this issue. If it becomes ` +
    `free, you can comment /take again. Other issues ready to start are in the Next ` +
    `column: ${BOARD_URL}`,

  pr_open: (login, prs) =>
    `${mention(login)}, pull request ${prs.map((n) => `#${n}`).join(', ')} already says it ` +
    `fixes this issue, so it cannot be taken now. If that pull request is closed without ` +
    `merging, comment /take again. Other issues ready to start are in the Next column: ` +
    `${BOARD_URL}`,

  needs_decision: (login) =>
    `${mention(login)}, this issue still needs a decision before work can start ` +
    `(label "needs decision"), so it cannot be taken yet. Once the label is removed, ` +
    `comment /take again.`,

  parent: (login, subIssues, more) =>
    `${mention(login)}, this issue is split into smaller ones, so it cannot be taken as ` +
    `a whole. Pick one of these and comment /take there:\n\n` +
    subIssues.map((n) => `- #${n}`).join('\n') +
    (more > 0 ? `\n\nand ${more} more in the list of sub-issues above.` : ''),

  limit: (login, others) =>
    `${mention(login)}, you already have ${others.length} open issues assigned in this repository ` +
    `(${others.map((n) => `#${n}`).join(', ')}), and the limit is ${CLAIM_LIMIT} at a time ` +
    `for new contributors. Finish one or give it back with /drop there, then comment ` +
    `/take here again.`,

  assign_failed: (login) =>
    `${mention(login)}, GitHub did not accept the assignment, so the issue is still free. ` +
    `Please try /take again later, or ask a maintainer here to assign it.`,

  dropped_self: (login) =>
    `${mention(login)}, you are no longer assigned. The issue is free again and anyone ` +
    `can take it with /take.`,

  dropped_by_maintainer: (login, holders) =>
    `${mention(login)} removed ${list(holders)} from this issue. It is free again and ` +
    `anyone can take it with /take.`,

  drop_failed: (login) =>
    `${mention(login)}, GitHub did not accept the change, so the assignment stays as it ` +
    `was. Please try /drop again later, or ask a maintainer here.`,

  drop_nobody: (login) =>
    `${mention(login)}, nobody is assigned to this issue, so there is nothing to drop. ` +
    `Comment /take to start on it.`,

  drop_not_yours: (login) =>
    `${mention(login)}, only the person assigned or a maintainer can drop this issue, so ` +
    `nothing changed.`,

  // From the plan's date. `estimate` is the plan from "/take", null for one by hand
  // (HAND_PLAN_DAYS from the assignment); `until` is the plan's date, or '' for a claim
  // without a plan (a pull request's claim after that pull request was closed). `today`
  // and `releaseOn` are dates as "2026-12-24".
  reminder: (login, issue, { estimate = null, until = '', today = '', releaseOn }) => {
    const length = estimate ? `about ${estimateWords(estimate.text)}` : `${HAND_PLAN_DAYS / 7} weeks from the assignment`;
    const opening = !until
      ? 'this issue is assigned to you, and no open pull request says it fixes it now.'
      : until === today
        ? `today is the planned date for this issue (${length}).`
        : `the planned date for this issue, ${until} (${length}), has passed.`;
    return (
      `${reminderMarker(login)}\n` +
      `${mention(login)}, ${opening} How is it going? ` +
      keepRule(issue, `on ${releaseOn}`, until ? 'a new plan' : 'a plan', EXAMPLE) +
      ' If you have stopped, comment /drop.'
    );
  },

  // `planned` is false for a claim without a plan, as for `reminder`.
  released: (login, planned = true) =>
    `${mention(login)}, this issue is free again: ` +
    (planned ? 'its planned date has passed' : 'no open pull request says it fixes it') +
    `, and there has been no word from you here in the ${GRACE_DAYS} days since the ` +
    `reminder or your last comment. Anyone can take it with /take. If you are still ` +
    `working on it, comment /take with a time to claim it again.`,

  done_in: (pr) => `Done in #${pr}.`,

  // `refused` is a list of { number, reason } from rules.decideTake.
  pr_not_claimed: (login, refused) =>
    `${PR_NOTE_MARKER}\n` +
    `${mention(login)}, this pull request does not claim these issues:\n\n` +
    refused.map(({ number, reason }) => `- #${number}: ${PR_REASONS[reason] || PR_REASONS.taken}`).join('\n') +
    `\n\nThey stay where they are on the board, and merging still closes them.`,

  pr_no_issue: () =>
    `${PR_NO_ISSUE_MARKER}\n` +
    'Thanks for this pull request! For a change of this size, please link the issue it fixes ' +
    'with `Fixes #N` in the description, or open one first, so the work shows up on the ' +
    'board and others can see it is taken. See CONTRIBUTING.md.',
};

module.exports = {
  texts,
  reminderMarker,
  estimateMarker,
  readEstimate,
  estimateWords,
  PR_NOTE_MARKER,
  PR_NO_ISSUE_MARKER,
  BOARD_URL,
};
