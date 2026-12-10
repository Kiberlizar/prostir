// Entry point, called from .github/workflows/claims.yml through actions/github-script.
// Everything untrusted (comment bodies, pull request bodies, titles, branch names) is
// read here from the event payload as data; none of it reaches a shell or the source of
// a script.

'use strict';

const { makeApi } = require('./api.js');
const { makeBoard } = require('./board.js');
const handlers = require('./handlers.js');

module.exports = async function run({ github, context, core }) {
  const dryRun = process.env.DRY_RUN === 'true';
  const log = core;
  const { owner, repo } = context.repo;
  const api = makeApi({ github, owner, repo, log, dryRun });
  const daily = context.eventName === 'schedule' || context.eventName === 'workflow_dispatch';
  // An event run has ten minutes (claims.yml): it waits out a rate limit for at most
  // four, then fails with a clear line and leaves the board to the daily pass.
  const retryBudgetMs = daily ? Infinity : 4 * 60 * 1000;
  const board = makeBoard({ token: process.env.PROJECT_TOKEN, log, dryRun, retryBudgetMs });
  const ctx = { api, board, log };
  const payload = context.payload;

  switch (context.eventName) {
    case 'issue_comment':
      return handlers.onComment(ctx, payload);
    case 'issues':
      return handlers.onIssue(ctx, payload);
    case 'pull_request_target':
      return handlers.onPullRequest(ctx, payload);
    case 'schedule':
    case 'workflow_dispatch':
      if (dryRun) log.notice('Dry run: nothing is changed, the log says what would be.');
      return handlers.daily(ctx, Date.now());
    default:
      log.info(`Nothing to do for the event ${context.eventName}.`);
  }
};
