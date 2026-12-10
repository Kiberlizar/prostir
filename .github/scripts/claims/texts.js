// The bot's replies. Each one says what happened and what happens next. They name
// people by login and issues by number only: titles and comment text are never copied
// into a reply, so nothing a stranger wrote is posted again under the bot's name.

'use strict';

const { CLAIM_LIMIT, REMIND_AFTER_DAYS, RELEASE_AFTER_DAYS } = require('./rules.js');

const BOARD_URL = 'https://github.com/orgs/prostir-app/projects/1';

// A hidden marker in each reminder, so the daily pass can tell that one was already
// posted for this assignee and not post it again until they are active once more.
function reminderMarker(login) {
  return `<!-- prostir-claims: reminder for ${login.toLowerCase()} -->`;
}

function mention(login) {
  return `@${login}`;
}

function list(logins) {
  return logins.map(mention).join(', ');
}

const keepRule = (issue) =>
  `If there is no activity from you here for ${RELEASE_AFTER_DAYS} days, it becomes free ` +
  `for others (you get a reminder after ${REMIND_AFTER_DAYS}). A comment here or an open ` +
  `pull request that says "Fixes #${issue}", even a draft, keeps it yours.`;

const texts = {
  taken: (login, issue) =>
    `${mention(login)}, this issue is yours now. ${keepRule(issue)} To give it back, ` +
    `comment /drop.`,

  renewed: (login, issue) =>
    `${mention(login)}, your claim is renewed and the ${RELEASE_AFTER_DAYS} days start again ` +
    `from now. An open pull request that says "Fixes #${issue}", even a draft, keeps it yours ` +
    `without further comments.`,

  closed: (login) =>
    `${mention(login)}, this issue is closed, so there is nothing to take or drop here. ` +
    `Open issues ready to start are in the Next column: ${BOARD_URL}`,

  taken_by_other: (login, holders) =>
    `${mention(login)}, ${list(holders)} ${holders.length > 1 ? 'are' : 'is'} already ` +
    `working on this issue. If it becomes ` +
    `free, you can comment /take again. Other issues ready to start are in the Next ` +
    `column: ${BOARD_URL}`,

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
    `${mention(login)}, you already have ${others.length} open issues assigned ` +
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

  reminder: (login, issue) =>
    `${reminderMarker(login)}\n` +
    `${mention(login)}, there has been no activity from you on this issue for ` +
    `${REMIND_AFTER_DAYS} days. If you are still on it, a comment here or an open pull ` +
    `request that says "Fixes #${issue}", even a draft, keeps it yours. Otherwise it becomes ` +
    `free for others in a few days. If you have stopped, comment /drop.`,

  released: (login) =>
    `${mention(login)}, this issue had no activity for ${RELEASE_AFTER_DAYS} days, so it ` +
    `is free again and anyone can take it with /take. If you are still working on it, ` +
    `comment /take to claim it again.`,

  done_in: (pr) => `Done in #${pr}.`,
};

module.exports = { texts, reminderMarker, BOARD_URL };
