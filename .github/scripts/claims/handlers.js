// What the bot does for each kind of event. The decisions come from rules.js and the
// words from texts.js; `api` (api.js) and `board` (board.js) do the calls, and the tests
// pass fakes of both. Board writes come last in each handler, so a board that fails
// (a token without access, a renamed column) does not stop a reply or an assignment.

'use strict';

const rules = require('./rules.js');
const { texts, reminderMarker } = require('./texts.js');

const MAX_LISTED_SUB_ISSUES = 5;

function logins(issue) {
  return (issue.assignees || []).map((a) => a.login);
}

function labelNames(issue) {
  return (issue.labels || []).map((label) => (typeof label === 'string' ? label : label.name));
}

// Open pull requests by the issue numbers they say they fix: Map<number, pr[]>.
async function referencesByIssue(api) {
  const byIssue = new Map();
  for (const pr of await api.listOpenPulls()) {
    for (const number of rules.parseRefs(pr.body, api.repoFullName)) {
      if (!byIssue.has(number)) byIssue.set(number, []);
      byIssue.get(number).push(pr);
    }
  }
  return byIssue;
}

// The board column of one issue, from its current state. `pr` ({ number, open, refs })
// is the pull request of the event being handled: its state and body in the event are
// newer than what the list of open pull requests may show yet.
async function updateStatus({ api, board }, number, pr) {
  if (!board.enabled) return;
  const issue = await api.getIssue(number);
  if (!issue || issue.pull_request) return;
  const byIssue = await referencesByIssue(api);
  let prs = (byIssue.get(number) || []).map((p) => p.number);
  if (pr) {
    prs = prs.filter((n) => n !== pr.number);
    if (pr.open && pr.refs.includes(number)) prs.push(pr.number);
  }
  const closed = issue.state === 'closed';
  const openSubIssueCount = closed ? 0 : (await api.openSubIssues(issue)).length;
  const status = rules.computeStatus({
    closed,
    hasOpenPr: prs.length > 0,
    assignees: logins(issue),
    labels: labelNames(issue),
    openSubIssueCount,
  });
  await board.setStatus(issue, status);
}

async function take(ctx, issue, login) {
  const { api } = ctx;
  const assignees = logins(issue);
  const isMaintainer = await api.isMaintainer(login);
  const subIssues = await api.openSubIssues(issue);
  const alreadyHolds = assignees.some((a) => rules.sameLogin(a, login));
  const openAssigned =
    isMaintainer || alreadyHolds ? [] : (await api.openAssignedIssues(login)).filter((n) => n !== issue.number);
  const decision = rules.decideTake({
    login,
    closed: false,
    assignees,
    labels: labelNames(issue),
    openSubIssues: subIssues,
    isMaintainer,
    openAssigned,
  });
  const n = issue.number;
  switch (decision.action) {
    case 'renew':
      return api.comment(n, texts.renewed(login, n));
    case 'assign': {
      let assigned = false;
      try {
        assigned = await api.addAssignee(n, login);
      } catch (error) {
        ctx.log.warning(`Assigning @${login} to #${n} failed: ${error.message}`);
      }
      return api.comment(n, assigned ? texts.taken(login, n) : texts.assign_failed(login));
    }
    default:
      return api.comment(n, refusal(login, decision, subIssues));
  }
}

function refusal(login, decision, subIssues) {
  switch (decision.reason) {
    case 'taken':
      return texts.taken_by_other(login, decision.holders);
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

// An issue was opened, reopened, assigned, unassigned or relabelled: its column may move.
async function onIssue(ctx, payload) {
  if (!payload.issue || payload.issue.pull_request) return;
  await updateStatus(ctx, payload.issue.number);
}

// A pull request was opened, edited, reopened or closed. Its code is never checked out
// or run: only its body is read, as text.
async function onPullRequest(ctx, payload) {
  const { api, log } = ctx;
  const pr = payload.pull_request;
  const refs = rules.parseRefs(pr.body, api.repoFullName);
  const open = pr.state === 'open';
  const event = { number: pr.number, open, refs };

  if (payload.action === 'closed') {
    for (const number of refs) {
      const issue = await api.getIssue(number);
      if (!issue || issue.pull_request) continue;
      if (pr.merged && issue.state === 'open') {
        await api.comment(number, texts.done_in(pr.number));
        await api.closeIssue(number);
      }
    }
    for (const number of refs) await updateStatus(ctx, number, event);
    return;
  }

  // An edit can also remove a reference: that issue's column is computed again.
  const before =
    payload.action === 'edited' && payload.changes && payload.changes.body
      ? rules.parseRefs(payload.changes.body.from, api.repoFullName)
      : [];
  const removed = before.filter((n) => !refs.includes(n));

  if (open) {
    const author = pr.user;
    for (const number of refs) {
      const issue = await api.getIssue(number);
      if (!issue || issue.pull_request || issue.state !== 'open') continue;
      // A pull request for a free issue is a claim by its author. Bots do not claim.
      if (logins(issue).length === 0 && author && author.type !== 'Bot') {
        let assigned = false;
        try {
          assigned = await api.addAssignee(number, author.login);
        } catch (error) {
          log.warning(`Assigning @${author.login} to #${number} failed: ${error.message}`);
        }
        if (!assigned) {
          log.notice(`GitHub did not assign @${author.login} to #${number}; the pull request still moves it to In review.`);
        }
      }
    }
  }
  for (const number of [...refs, ...removed]) await updateStatus(ctx, number, event);
}

// The daily pass: reminders and releases of idle claims, then the whole board.
async function daily(ctx, now) {
  const { api, board, log } = ctx;
  const issues = await api.listOpenIssues();
  const byIssue = await referencesByIssue(api);
  const wanted = [];
  for (const issue of issues) {
    const n = issue.number;
    let assignees = logins(issue);
    const prs = byIssue.get(n) || [];
    for (const login of [...assignees]) {
      if (await api.isMaintainer(login)) continue;
      const own = prs.filter((pr) => rules.sameLogin(pr.author, login));
      let decision;
      if (own.length > 0) {
        decision = rules.decideExpiry({ now, hasOpenPr: true });
      } else {
        const comments = issue.comments > 0 ? await api.listComments(n) : [];
        const marker = reminderMarker(login);
        const reminders = comments.filter((c) => c.isBot && c.body.includes(marker)).map((c) => Date.parse(c.createdAt));
        decision = rules.decideExpiry({
          now,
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
    const openSubIssueCount = (await api.openSubIssues(issue)).length;
    const status = rules.computeStatus({
      closed: false,
      hasOpenPr: prs.length > 0,
      assignees,
      labels: labelNames(issue),
      openSubIssueCount,
    });
    wanted.push({ issue, status });
  }
  await board.reconcile(wanted);
}

module.exports = { onComment, onIssue, onPullRequest, daily, updateStatus };
