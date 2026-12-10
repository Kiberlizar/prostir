// The repository side of the bot: issues, comments, assignees and pull requests, through
// the Octokit client that actions/github-script gives (authenticated with GITHUB_TOKEN).
// Kept thin and free of decisions, so that the handlers can be tested with a fake of it.
// In a dry run every write is only logged.

'use strict';

const { sameLogin, toMs } = require('./rules.js');

// "owner/repo#N", lower case, from an issue of the REST API.
function issueKey(issue) {
  const repoPath = String(issue.repository_url || '').replace(/^.*\/repos\//, '');
  return `${repoPath}#${issue.number}`.toLowerCase();
}

function makeApi({ github, owner, repo, log, dryRun }) {
  const base = { owner, repo };
  const maintainers = new Map();
  let openPulls = null;
  let openIssues = null;

  async function getIssue(number) {
    try {
      const { data } = await github.rest.issues.get({ ...base, issue_number: number });
      return data;
    } catch (error) {
      // A number that is not an issue here, or one that was deleted or moved.
      if (error.status === 404 || error.status === 410) return null;
      throw error;
    }
  }

  // The newest event of the issue that `matches`, or null.
  async function latestEvent(number, matches) {
    const events = await github.paginate(github.rest.issues.listEvents, { ...base, issue_number: number, per_page: 100 });
    let latest = null;
    for (const event of events) {
      if (!matches(event)) continue;
      const at = toMs(event.created_at);
      if (at !== null && (latest === null || at > latest.at)) latest = { at, event };
    }
    return latest;
  }

  // The newest assignment of this person to the issue, as { at, byHand }, or null.
  // `byHand` is true when a person other than the assignee made it (a maintainer
  // assigning someone); the bot's own assignments, for "/take" and pull requests, and a
  // person assigning themselves are not.
  async function lastAssignment(number, login) {
    const found = await latestEvent(number, (e) => e.event === 'assigned' && e.assignee && sameLogin(e.assignee.login, login));
    if (!found) return null;
    const actor = found.event.actor;
    const byHand = Boolean(actor && actor.type !== 'Bot' && !sameLogin(actor.login, login));
    return { at: found.at, byHand };
  }

  return {
    repoFullName: `${owner}/${repo}`,

    getIssue,

    // Every open issue, without pull requests (the issues API lists both). Read once
    // per run, and again after the bot closes an issue.
    async listOpenIssues() {
      if (!openIssues) {
        const all = await github.paginate(github.rest.issues.listForRepo, {
          ...base,
          state: 'open',
          per_page: 100,
        });
        openIssues = all.filter((issue) => !issue.pull_request);
      }
      return openIssues;
    },

    // The open issues whose text mentions "#N": one search, for the issues that may
    // depend on N. The caller reads each one's dependencies to be sure.
    async searchOpenMentioning(number) {
      const { data } = await github.request('GET /search/issues', {
        q: `repo:${owner}/${repo} is:issue is:open in:body "#${number}"`,
        per_page: 100,
      });
      return data.items || [];
    },

    // Every open pull request, drafts too, on any base branch. Read once per run.
    async listOpenPulls() {
      if (!openPulls) {
        const all = await github.paginate(github.rest.pulls.list, {
          ...base,
          state: 'open',
          per_page: 100,
        });
        openPulls = all.map((pr) => ({
          number: pr.number,
          body: pr.body || '',
          author: pr.user ? pr.user.login : '',
          isBot: Boolean(pr.user && pr.user.type === 'Bot'),
          updatedAt: pr.updated_at,
        }));
      }
      return openPulls;
    },

    // Pull requests merged since the given time, as { number, body, author, mergedAt }. Closed
    // pull requests come newest first by update, so the listing stops at the first
    // page that reaches back past that time.
    async listMergedPullsSince(sinceMs) {
      const all = await github.paginate(
        github.rest.pulls.list,
        { ...base, state: 'closed', sort: 'updated', direction: 'desc', per_page: 100 },
        (response, done) => {
          if (response.data.some((pr) => Date.parse(pr.updated_at) < sinceMs)) done();
          return response.data;
        },
      );
      return all
        .filter((pr) => pr.merged_at && Date.parse(pr.merged_at) >= sinceMs)
        .map((pr) => ({
          number: pr.number,
          body: pr.body || '',
          author: pr.user ? pr.user.login : '',
          mergedAt: Date.parse(pr.merged_at),
        }));
    },

    // The open sub-issues of an issue, as { number, assignees }. The summary that comes
    // with the issue saves a call for the many issues that have none.
    async openSubIssues(issue) {
      const summary = issue.sub_issues_summary;
      if (summary && summary.total === 0) return [];
      try {
        const subs = await github.paginate('GET /repos/{owner}/{repo}/issues/{issue_number}/sub_issues', {
          ...base,
          issue_number: issue.number,
          per_page: 100,
        });
        return subs
          .filter((sub) => sub.state === 'open')
          .map((sub) => ({ number: sub.number, assignees: (sub.assignees || []).map((a) => a.login) }));
      } catch (error) {
        if (error.status === 404) return [];
        throw error;
      }
    },

    // The open issues that block this one through GitHub's own dependencies, as
    // "owner/repo#N" keys (a blocker may be in another repository). The summary that
    // comes with the issue saves a call for the many issues that have none.
    async openBlockers(issue) {
      const summary = issue.issue_dependencies_summary;
      if (summary && !summary.total_blocked_by) return [];
      try {
        const blockers = await github.paginate('GET /repos/{owner}/{repo}/issues/{issue_number}/dependencies/blocked_by', {
          ...base,
          issue_number: issue.number,
          per_page: 100,
        });
        return blockers.filter((b) => b.state === 'open').map((b) => issueKey(b));
      } catch (error) {
        if (error.status === 404) return [];
        throw error;
      }
    },

    // The numbers of the issues of this repository that this one blocks through GitHub's
    // own dependencies.
    async blocking(number) {
      try {
        const blocked = await github.paginate('GET /repos/{owner}/{repo}/issues/{issue_number}/dependencies/blocking', {
          ...base,
          issue_number: number,
          per_page: 100,
        });
        return blocked.filter((b) => issueKey(b).startsWith(`${owner}/${repo}#`.toLowerCase())).map((b) => b.number);
      } catch (error) {
        if (error.status === 404) return [];
        throw error;
      }
    },

    // Write, maintain or admin. Anyone else (a stranger to a public repository gets
    // "read", someone unknown a 404) is a contributor with the claim limit.
    async isMaintainer(login) {
      const key = login.toLowerCase();
      if (!maintainers.has(key)) {
        let maintainer = false;
        try {
          const { data } = await github.rest.repos.getCollaboratorPermissionLevel({ ...base, username: login });
          maintainer =
            ['admin', 'maintain', 'write'].includes(data.role_name) || ['admin', 'write'].includes(data.permission);
        } catch (error) {
          if (error.status !== 404) throw error;
        }
        maintainers.set(key, maintainer);
      }
      return maintainers.get(key);
    },

    // The numbers of the open issues assigned to this person, pull requests left out.
    async openAssignedIssues(login) {
      const all = await github.paginate(github.rest.issues.listForRepo, {
        ...base,
        state: 'open',
        assignee: login,
        per_page: 100,
      });
      return all.filter((issue) => !issue.pull_request).map((issue) => issue.number);
    },

    // True when the person is assigned afterwards. GitHub answers success but leaves out
    // a login it may not assign (someone who has not taken part in the issue), so the
    // answer's list of assignees is what counts.
    async addAssignee(number, login) {
      if (dryRun) {
        log.info(`Dry run: would assign @${login} to #${number}.`);
        return true;
      }
      const { data } = await github.rest.issues.addAssignees({ ...base, issue_number: number, assignees: [login] });
      return (data.assignees || []).some((a) => sameLogin(a.login, login));
    },

    // True when none of the logins is assigned afterwards.
    async removeAssignees(number, logins) {
      if (dryRun) {
        log.info(`Dry run: would unassign ${logins.map((l) => `@${l}`).join(', ')} from #${number}.`);
        return true;
      }
      const { data } = await github.rest.issues.removeAssignees({ ...base, issue_number: number, assignees: logins });
      return !(data.assignees || []).some((a) => logins.some((l) => sameLogin(a.login, l)));
    },

    async comment(number, body) {
      if (dryRun) {
        log.info(`Dry run: would comment on #${number}: ${body.split('\n').pop()}`);
        return;
      }
      await github.rest.issues.createComment({ ...base, issue_number: number, body });
    },

    async closeIssue(number) {
      if (dryRun) {
        log.info(`Dry run: would close #${number}.`);
        return;
      }
      await github.rest.issues.update({ ...base, issue_number: number, state: 'closed', state_reason: 'completed' });
      openIssues = null;
    },

    // The comments of an issue as { author, isBot, body, at }, where "at" is the last
    // time the comment was written or edited.
    async listComments(number) {
      const all = await github.paginate(github.rest.issues.listComments, { ...base, issue_number: number, per_page: 100 });
      return all.map((c) => ({
        author: c.user ? c.user.login : '',
        isBot: Boolean(c.user && c.user.type === 'Bot'),
        body: c.body || '',
        createdAt: c.created_at,
        at: c.updated_at || c.created_at,
      }));
    },

    lastAssignment,

    // When this person was last assigned to the issue, in milliseconds, or null.
    async assignedAt(number, login) {
      const found = await lastAssignment(number, login);
      return found ? found.at : null;
    },

    // When the issue was last reopened, in milliseconds, or null.
    async reopenedAt(number) {
      const found = await latestEvent(number, (e) => e.event === 'reopened');
      return found ? found.at : null;
    },
  };
}

module.exports = { makeApi };
