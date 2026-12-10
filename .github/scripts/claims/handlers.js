// What the bot does for each kind of event. The decisions come from rules.js and the
// words from texts.js; `api` (api.js) and `board` (board.js) do the calls, and the tests
// pass fakes of both. Board writes come last in each handler, so a board that fails
// (a token without access, a renamed column) does not stop a reply or an assignment.

'use strict';

const rules = require('./rules.js');
const { texts, reminderMarker, PR_NOTE_MARKER } = require('./texts.js');

const MAX_LISTED_SUB_ISSUES = 5;

// How far back the daily pass looks for merged pull requests whose issues are still
// open (the run for the merge failed or never came).
const MERGED_LOOKBACK_DAYS = 7;

function logins(issue) {
  return (issue.assignees || []).map((a) => a.login);
}

function labelNames(issue) {
  return (issue.labels || []).map((label) => (typeof label === 'string' ? label : label.name));
}

// The issues a pull request counts for, which depends on whether its author maintains
// the repository.
async function refsOf(api, body, author) {
  const byMaintainer = Boolean(author) && (await api.isMaintainer(author));
  return rules.prRefs(body, api.repoFullName, byMaintainer);
}

// Open pull requests by the issue numbers they count for: Map<number, pr[]>.
async function referencesByIssue(api) {
  const byIssue = new Map();
  for (const pr of await api.listOpenPulls()) {
    for (const number of await refsOf(api, pr.body, pr.isBot ? '' : pr.author)) {
      if (!byIssue.has(number)) byIssue.set(number, []);
      byIssue.get(number).push(pr);
    }
  }
  return byIssue;
}

// The open pull requests that count for an issue. `pr` ({ number, open, refs, author })
// is the pull request of the event being handled: its state and body in the event are
// newer than what the list of open pull requests may show yet.
function prsFor(byIssue, number, pr) {
  let prs = byIssue.get(number) || [];
  if (pr) {
    prs = prs.filter((p) => p.number !== pr.number);
    if (pr.open && pr.refs.includes(number)) prs = [...prs, pr];
  }
  return prs;
}

// The issues this one still waits for, as "#N" (or "owner/repo#N" for another
// repository): GitHub's own "blocked by" and the "## Dependencies" section of its body.
// `openNumbers`, when given, is the set of open issue numbers of the repository, which
// saves a call per dependency in the daily pass.
async function openDependencies(api, issue, openNumbers) {
  const open = new Set(await api.openBlockers(issue));
  for (const number of rules.parseDependencies(issue.body, api.repoFullName)) {
    const key = `${api.repoFullName}#${number}`.toLowerCase();
    if (open.has(key)) continue;
    let isOpen;
    if (openNumbers) {
      isOpen = openNumbers.has(number);
    } else {
      const dependency = await api.getIssue(number);
      isOpen = Boolean(dependency && !dependency.pull_request && dependency.state === 'open');
    }
    if (isOpen) open.add(key);
  }
  const ours = `${api.repoFullName}#`.toLowerCase();
  return [...open].map((key) => (key.startsWith(ours) ? `#${key.slice(ours.length)}` : key));
}

// The column the rule gives an issue. Sub-issues and dependencies are only looked up
// when the rest of the rule would put the issue in Next, the one column they decide.
async function statusOf(api, issue, { assignees, hasOpenPr, openNumbers }) {
  const facts = {
    closed: issue.state === 'closed',
    hasOpenPr,
    assignees,
    labels: labelNames(issue),
    openSubIssueCount: 0,
    openDependencyCount: 0,
  };
  if (rules.computeStatus(facts) !== rules.STATUS.NEXT) return rules.computeStatus(facts);
  facts.openSubIssueCount = (await api.openSubIssues(issue)).length;
  facts.openDependencyCount = (await openDependencies(api, issue, openNumbers)).length;
  return rules.computeStatus(facts);
}

// The board column of one issue, from its current state.
async function updateStatus({ api, board }, number, pr) {
  if (!board.enabled) return;
  const issue = await api.getIssue(number);
  if (!issue || issue.pull_request) return;
  const byIssue = await referencesByIssue(api);
  const assignees = logins(issue);
  const hasOpenPr = rules.reviewingPrs(prsFor(byIssue, number, pr), assignees).length > 0;
  await board.setStatus(issue, await statusOf(api, issue, { assignees, hasOpenPr }));
}

// When an issue closes or reopens, the open issues that depend on it may move in or out
// of Next. They are found at once, not left to the daily pass: by GitHub's own
// "blocking" list and by the "## Dependencies" sections of the open issues.
async function updateDependents(ctx, number) {
  const { api, board } = ctx;
  if (!board.enabled) return;
  const dependents = new Set(await api.blocking(number));
  for (const issue of await api.listOpenIssues()) {
    if (rules.parseDependencies(issue.body, api.repoFullName).includes(number)) dependents.add(issue.number);
  }
  for (const dependent of dependents) await updateStatus(ctx, dependent);
}

// Whether `login` may claim the issue now: the same rule for "/take" and for a pull
// request. `claimedNow` are issues this run has just given the same person, which the
// list of their assigned issues may not show yet.
async function decideClaim(api, issue, login, byIssue, { excludePr = null, claimedNow = [] } = {}) {
  const assignees = logins(issue);
  const isMaintainer = await api.isMaintainer(login);
  const subIssues = await api.openSubIssues(issue);
  const holds = assignees.some((a) => rules.sameLogin(a, login));
  const openAssigned =
    isMaintainer || holds
      ? []
      : [...new Set([...(await api.openAssignedIssues(login)), ...claimedNow])].filter((n) => n !== issue.number);
  const otherPrs = (byIssue.get(issue.number) || [])
    .filter((p) => p.number !== excludePr && !p.isBot && !rules.sameLogin(p.author, login))
    .map((p) => p.number);
  const decision = rules.decideTake({
    login,
    closed: issue.state === 'closed',
    assignees,
    labels: labelNames(issue),
    openSubIssues: subIssues,
    isMaintainer,
    openAssigned,
    otherPrs,
    openDependencies: await openDependencies(api, issue),
  });
  return { decision, subIssues };
}

// Assigns and then checks that no one else was assigned in the same moment (two claims
// run side by side, each in its own run). The one assigned later steps back. Returns
// { ok } or { ok: false, lostTo }.
async function assign(ctx, number, login) {
  const { api, log } = ctx;
  let ok = false;
  try {
    ok = await api.addAssignee(number, login);
  } catch (error) {
    log.warning(`Assigning @${login} to #${number} failed: ${error.message}`);
  }
  if (!ok) return { ok: false };
  const after = await api.getIssue(number);
  const others = after ? logins(after).filter((a) => !rules.sameLogin(a, login)) : [];
  if (others.length === 0) return { ok: true };
  const mine = await api.assignedAt(number, login);
  for (const other of others) {
    const theirs = await api.assignedAt(number, other);
    const earlier =
      theirs !== null &&
      (mine === null || theirs < mine || (theirs === mine && other.toLowerCase() < login.toLowerCase()));
    if (earlier) {
      log.info(`@${other} claimed #${number} first; @${login} steps back.`);
      await api.removeAssignees(number, [login]);
      return { ok: false, lostTo: others };
    }
  }
  return { ok: true };
}

async function take(ctx, issue, login) {
  const { api } = ctx;
  const byIssue = await referencesByIssue(api);
  const { decision, subIssues } = await decideClaim(api, issue, login, byIssue);
  const n = issue.number;
  switch (decision.action) {
    case 'renew':
      return api.comment(n, texts.renewed(login, n));
    case 'assign': {
      const result = await assign(ctx, n, login);
      if (result.ok) return api.comment(n, texts.taken(login, n, decision.waitsFor));
      if (result.lostTo) return api.comment(n, texts.taken_by_other(login, result.lostTo));
      return api.comment(n, texts.assign_failed(login));
    }
    default:
      if (decision.reason === 'depends') return api.comment(n, await dependsReply(api, login, decision.dependencies));
      return api.comment(n, refusal(login, decision, subIssues));
  }
}

// The refusal for an issue that waits for others: up to five of them, and which of
// those (in this repository) nobody holds, to take first.
async function dependsReply(api, login, dependencies) {
  const listed = dependencies.slice(0, MAX_LISTED_SUB_ISSUES);
  const free = [];
  for (const label of listed) {
    if (!label.startsWith('#')) continue;
    const dependency = await api.getIssue(Number(label.slice(1)));
    if (dependency && dependency.state === 'open' && logins(dependency).length === 0) free.push(label);
  }
  return texts.depends(login, listed, dependencies.length - listed.length, free);
}

function refusal(login, decision, subIssues) {
  switch (decision.reason) {
    case 'taken':
      return texts.taken_by_other(login, decision.holders);
    case 'pr-open':
      return texts.pr_open(login, decision.prs);
    case 'needs-decision':
      return texts.needs_decision(login);
    case 'parent': {
      // Free ones first: those are the ones that can be taken right away.
      const ordered = [...subIssues.filter((s) => s.assignees.length === 0), ...subIssues.filter((s) => s.assignees.length > 0)];
      const listed = ordered.slice(0, MAX_LISTED_SUB_ISSUES).map((s) => s.number);
      return texts.parent(login, listed, ordered.length - listed.length);
    }
    case 'limit':
      return texts.limit(login, decision.others);
    default:
      return texts.closed(login);
  }
}

async function drop(ctx, issue, login) {
  const { api } = ctx;
  const assignees = logins(issue);
  const isMaintainer = assignees.some((a) => rules.sameLogin(a, login)) ? false : await api.isMaintainer(login);
  const decision = rules.decideDrop({ login, closed: false, assignees, isMaintainer });
  const n = issue.number;
  if (decision.action !== 'drop') {
    return api.comment(n, decision.reason === 'nobody' ? texts.drop_nobody(login) : texts.drop_not_yours(login));
  }
  let removed = false;
  try {
    removed = await api.removeAssignees(n, decision.logins);
  } catch (error) {
    ctx.log.warning(`Unassigning from #${n} failed: ${error.message}`);
  }
  if (!removed) return api.comment(n, texts.drop_failed(login));
  return api.comment(n, decision.self ? texts.dropped_self(login) : texts.dropped_by_maintainer(login, decision.logins));
}

// A new comment on an issue: "/take" or "/drop" on a line of its own.
async function onComment(ctx, payload) {
  const { api, log } = ctx;
  if (!payload.issue || payload.issue.pull_request) return;
  const author = payload.comment && payload.comment.user;
  if (!author || author.type === 'Bot') return;
  const command = rules.parseCommand(payload.comment.body);
  if (!command) {
    log.info('The comment has no command on a line of its own.');
    return;
  }
  const number = payload.issue.number;
  // The payload is a snapshot from when the comment was made; read the issue again so
  // that a claim made a moment ago is seen.
  const issue = await api.getIssue(number);
  if (!issue) return;
  log.info(`/${command} by @${author.login} on #${number}.`);
  if (issue.state === 'closed') {
    await api.comment(number, texts.closed(author.login));
    return;
  }
  if (command === 'take') await take(ctx, issue, author.login);
  else await drop(ctx, issue, author.login);
  await updateStatus(ctx, number);
}

// An issue was opened, reopened, closed, assigned, unassigned or relabelled: its column
// may move.
async function onIssue(ctx, payload) {
  if (!payload.issue || payload.issue.pull_request) return;
  await updateStatus(ctx, payload.issue.number);
  if (payload.action === 'closed' || payload.action === 'reopened') await updateDependents(ctx, payload.issue.number);
}

// Closes an issue that a merged pull request fixed, with a comment that says which.
async function closeDone(ctx, number, prNumber) {
  await ctx.api.comment(number, texts.done_in(prNumber));
  await ctx.api.closeIssue(number);
}

// One note per pull request about the issues it did not claim; later edits do not
// repeat it.
async function noteNotClaimed(ctx, prNumber, login, refused) {
  const comments = await ctx.api.listComments(prNumber);
  if (comments.some((c) => c.isBot && c.body.includes(PR_NOTE_MARKER))) return;
  await ctx.api.comment(prNumber, texts.pr_not_claimed(login, refused));
}

// A pull request was opened, edited, reopened or closed. Its code is never checked out
// or run: only its body is read, as text.
async function onPullRequest(ctx, payload) {
  const { api, log } = ctx;
  const pr = payload.pull_request;
  const user = pr.user || {};
  const refs = await refsOf(api, pr.body, user.type === 'Bot' ? '' : user.login);
  const event = { number: pr.number, open: pr.state === 'open', refs, author: user.login || '', isBot: user.type === 'Bot' };

  if (payload.action === 'closed') {
    for (const number of refs) {
      const issue = await api.getIssue(number);
      if (!issue || issue.pull_request) continue;
      if (pr.merged && issue.state === 'open') await closeDone(ctx, number, pr.number);
    }
    for (const number of refs) await updateStatus(ctx, number, event);
    return;
  }

  // An edit matters only when it changes which issues the pull request fixes; one that
  // removes a reference moves that issue back.
  let removed = [];
  if (payload.action === 'edited') {
    if (!payload.changes || !payload.changes.body) return;
    const before = await refsOf(api, payload.changes.body.from, event.isBot ? '' : event.author);
    if (before.length === refs.length && before.every((n) => refs.includes(n))) {
      log.info('The edit did not change which issues the pull request fixes.');
      return;
    }
    removed = before.filter((n) => !refs.includes(n));
  }

  // A pull request claims each free issue it fixes, under the same rules as "/take".
  // Bots do not claim.
  if (event.open && !event.isBot) {
    const byIssue = await referencesByIssue(api);
    const refused = [];
    const claimedNow = [];
    for (const number of refs) {
      const issue = await api.getIssue(number);
      if (!issue || issue.pull_request || issue.state !== 'open') continue;
      const { decision } = await decideClaim(api, issue, event.author, byIssue, { excludePr: pr.number, claimedNow });
      if (decision.action === 'assign') {
        const result = await assign(ctx, number, event.author);
        if (result.ok) claimedNow.push(number);
        else refused.push({ number, reason: result.lostTo ? 'taken' : 'failed' });
      } else if (decision.action === 'refuse') {
        refused.push({ number, reason: decision.reason });
      }
    }
    if (refused.length > 0) await noteNotClaimed(ctx, pr.number, event.author, refused);
  }
  for (const number of [...refs, ...removed]) await updateStatus(ctx, number, event);
}

// The daily pass: issues of recently merged pull requests that are still open, then
// reminders and releases of quiet claims, then the whole board.
async function daily(ctx, now) {
  const { api, board, log } = ctx;

  for (const pr of await api.listMergedPullsSince(now - MERGED_LOOKBACK_DAYS * rules.DAY_MS)) {
    for (const number of await refsOf(api, pr.body, pr.author)) {
      const issue = await api.getIssue(number);
      if (!issue || issue.pull_request || issue.state !== 'open') continue;
      // Reopened after the merge: someone wants it open.
      const reopened = await api.reopenedAt(number);
      if (reopened !== null && reopened > pr.mergedAt) continue;
      log.info(`#${number} is still open after #${pr.number} was merged: closing it.`);
      await closeDone(ctx, number, pr.number);
    }
  }

  const issues = await api.listOpenIssues();
  const openNumbers = new Set(issues.map((issue) => issue.number));
  const byIssue = await referencesByIssue(api);
  const wanted = [];
  for (const issue of issues) {
    const n = issue.number;
    const labels = labelNames(issue);
    let assignees = logins(issue);
    const prs = byIssue.get(n) || [];
    for (const login of [...assignees]) {
      if (await api.isMaintainer(login)) continue;
      const own = prs.filter((pr) => !pr.isBot && rules.sameLogin(pr.author, login));
      // The label `long claim` and an open pull request keep the claim before any
      // dates are read, which saves the calls for them.
      let decision = rules.decideExpiry({ now, labels, hasOpenPr: own.length > 0 });
      if (decision.reason !== 'long-claim' && decision.reason !== 'open-pr') {
        const comments = issue.comments > 0 ? await api.listComments(n) : [];
        const marker = reminderMarker(login);
        const reminders = comments.filter((c) => c.isBot && c.body.includes(marker)).map((c) => Date.parse(c.createdAt));
        decision = rules.decideExpiry({
          now,
          labels,
          claimedAt: await api.assignedAt(n, login),
          commentTimes: comments.filter((c) => !c.isBot && rules.sameLogin(c.author, login)).map((c) => c.at),
          hasOpenPr: false,
          lastReminderAt: reminders.length ? Math.max(...reminders) : null,
        });
      }
      const idle = decision.idleDays === undefined ? '' : `, idle ${decision.idleDays.toFixed(1)} days`;
      log.info(`#${n} @${login}: ${decision.action} (${decision.reason || 'idle'}${idle}).`);
      if (decision.action === 'remind') {
        await api.comment(n, texts.reminder(login, n));
      } else if (decision.action === 'release') {
        if (await api.removeAssignees(n, [login])) {
          await api.comment(n, texts.released(login));
          assignees = assignees.filter((a) => !rules.sameLogin(a, login));
        } else {
          log.warning(`GitHub did not unassign @${login} from #${n}.`);
        }
      }
    }
    if (!board.enabled) continue;
    const hasOpenPr = rules.reviewingPrs(prs, assignees).length > 0;
    wanted.push({ issue, status: await statusOf(api, issue, { assignees, hasOpenPr, openNumbers }) });
  }
  await board.reconcile(wanted, api.repoFullName);
}

module.exports = { onComment, onIssue, onPullRequest, daily, updateStatus };
