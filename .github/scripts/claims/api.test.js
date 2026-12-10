'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { makeApi } = require('./api.js');

// A fake Octokit client that records which repository each call names.
function fakeGithub() {
  const calls = [];
  const record = (name) => async (params) => {
    calls.push([name, params]);
    return { data: name === 'permission' ? { role_name: 'read', permission: 'read' } : { number: params.issue_number } };
  };
  const github = {
    rest: {
      issues: { get: record('get'), listForRepo: 'listForRepo', listComments: 'listComments' },
      pulls: { list: 'pulls' },
      repos: { getCollaboratorPermissionLevel: record('permission') },
    },
    async paginate(route, params) {
      calls.push([typeof route === 'string' ? route : 'route', params]);
      return [];
    },
    async request(route, params) {
      calls.push([route, params]);
      return { data: { items: [] } };
    },
  };
  return { github, calls };
}

const silent = { info() {}, notice() {}, warning() {} };

test('every call names the repository of the run, not prostir', async () => {
  const { github, calls } = fakeGithub();
  const api = makeApi({ github, owner: 'prostir-app', repo: 'site', log: silent, dryRun: true });
  assert.equal(api.repoFullName, 'prostir-app/site');
  await api.getIssue(3);
  await api.listOpenIssues();
  await api.listOpenPulls();
  await api.isMaintainer('ann');
  await api.openAssignedIssues('ann');
  await api.searchOpenMentioning(3);
  for (const [name, params] of calls) {
    if (name === 'GET /search/issues') {
      assert.match(params.q, /^repo:prostir-app\/site /);
    } else {
      assert.equal(params.owner, 'prostir-app', name);
      assert.equal(params.repo, 'site', name);
    }
  }
  assert.equal(calls.length, 6);
});

test('an assignment by someone else is by hand; by the bot or by oneself it is not', async () => {
  const event = (login, actor, type, at) => ({
    event: 'assigned',
    assignee: { login },
    actor: { login: actor, type },
    created_at: at,
  });
  const events = {
    1: [event('ann', 'github-actions[bot]', 'Bot', '2026-12-01T00:00:00Z'), event('ann', 'max', 'User', '2026-12-02T00:00:00Z')],
    2: [event('ann', 'max', 'User', '2026-12-01T00:00:00Z'), event('ann', 'github-actions[bot]', 'Bot', '2026-12-02T00:00:00Z')],
    3: [event('ann', 'Ann', 'User', '2026-12-01T00:00:00Z'), event('bob', 'max', 'User', '2026-12-03T00:00:00Z')],
  };
  const github = {
    rest: { issues: { listEvents: 'listEvents' } },
    async paginate(route, params) {
      assert.equal(route, 'listEvents');
      return events[params.issue_number] || [];
    },
  };
  const api = makeApi({ github, owner: 'prostir-app', repo: 'prostir', log: silent, dryRun: true });
  assert.deepEqual(await api.lastAssignment(1, 'ann'), { at: Date.parse('2026-12-02T00:00:00Z'), byHand: true });
  assert.deepEqual(await api.lastAssignment(2, 'ann'), { at: Date.parse('2026-12-02T00:00:00Z'), byHand: false });
  assert.deepEqual(await api.lastAssignment(3, 'ann'), { at: Date.parse('2026-12-01T00:00:00Z'), byHand: false });
  assert.equal(await api.lastAssignment(4, 'ann'), null);
  assert.equal(await api.assignedAt(1, 'ann'), Date.parse('2026-12-02T00:00:00Z'));
});
