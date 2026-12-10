'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { makeBoard, PROJECT_ID, STATUS_FIELD_ID } = require('./board.js');

const OPTIONS = [
  { id: 'o-backlog', name: 'Backlog' },
  { id: 'o-next', name: 'Next' },
  { id: 'o-progress', name: 'In progress' },
  { id: 'o-review', name: 'In review' },
  { id: 'o-done', name: 'Done' },
];

function silentLog() {
  const notices = [];
  return { notices, info() {}, notice: (m) => notices.push(m), warning() {} };
}

// A fake GraphQL endpoint: answers by the first word of the operation's root field and
// records the mutations it was sent.
function fakeFetch({ options = OPTIONS, issueItems = [], projectItems = [] } = {}) {
  const mutations = [];
  const fetchImpl = async (_url, request) => {
    const { query, variables } = JSON.parse(request.body);
    let data;
    if (query.includes('ProjectV2SingleSelectField { name options')) {
      assert.equal(variables.field, STATUS_FIELD_ID);
      data = { node: { name: 'Status', options } };
    } else if (query.includes('projectItems(')) {
      data = { node: { projectItems: { nodes: issueItems } } };
    } else if (query.includes('items(first: 100')) {
      data = { node: { items: { pageInfo: { hasNextPage: false, endCursor: null }, nodes: projectItems } } };
    } else if (query.includes('addProjectV2ItemById')) {
      mutations.push(['add', variables.content]);
      data = { addProjectV2ItemById: { item: { id: `item-${variables.content}` } } };
    } else if (query.includes('updateProjectV2ItemFieldValue')) {
      assert.equal(variables.project, PROJECT_ID);
      mutations.push(['set', variables.item, variables.option]);
      data = { updateProjectV2ItemFieldValue: { projectV2Item: { id: variables.item } } };
    } else {
      throw new Error(`unexpected query: ${query}`);
    }
    return { ok: true, status: 200, json: async () => ({ data }) };
  };
  return { fetchImpl, mutations };
}

const issue = (n) => ({ number: n, node_id: `I_${n}` });
const item = (id, optionId) => ({ id, project: { id: PROJECT_ID }, fieldValueByName: optionId ? { optionId } : null });

test('without a token the board is skipped with one notice', async () => {
  const log = silentLog();
  const board = makeBoard({ token: '', log });
  assert.equal(board.enabled, false);
  await board.setStatus(issue(1), 'Next');
  assert.equal(log.notices.length, 1);
});

test('a missing column name stops the run', async () => {
  const { fetchImpl } = fakeFetch({ options: OPTIONS.filter((o) => o.name !== 'Next') });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await assert.rejects(board.setStatus(issue(1), 'Backlog'), /no option named "Next"/);
});

test('an issue not on the board is added, then set', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await board.setStatus(issue(1), 'Next');
  assert.deepEqual(mutations, [
    ['add', 'I_1'],
    ['set', 'item-I_1', 'o-next'],
  ]);
});

test('an item of another project does not count', async () => {
  const other = { id: 'x', project: { id: 'PVT_other' }, fieldValueByName: { optionId: 'o-next' } };
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [other] });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await board.setStatus(issue(1), 'Next');
  assert.deepEqual(mutations[0], ['add', 'I_1']);
});

test('a write only when the status differs', async () => {
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [item('i1', 'o-review')] });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await board.setStatus(issue(1), 'In review');
  assert.deepEqual(mutations, []);
  await board.setStatus(issue(1), 'In progress');
  assert.deepEqual(mutations, [['set', 'i1', 'o-progress']]);
});

test('the daily reconcile adds, sets and leaves alone', async () => {
  const projectItems = [
    { id: 'i1', content: { id: 'I_1' }, fieldValueByName: { optionId: 'o-next' } },
    { id: 'i2', content: { id: 'I_2' }, fieldValueByName: null },
    { id: 'pr', content: {}, fieldValueByName: null },
  ];
  const { fetchImpl, mutations } = fakeFetch({ projectItems });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await board.reconcile([
    { issue: issue(1), status: 'Next' },
    { issue: issue(2), status: 'Backlog' },
    { issue: issue(3), status: 'In progress' },
  ]);
  assert.deepEqual(mutations, [
    ['set', 'i2', 'o-backlog'],
    ['add', 'I_3'],
    ['set', 'item-I_3', 'o-progress'],
  ]);
});

test('a dry run writes nothing', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, dryRun: true });
  await board.reconcile([{ issue: issue(1), status: 'Next' }]);
  assert.deepEqual(mutations, []);
});

test('GraphQL errors are not swallowed', async () => {
  const fetchImpl = async () => ({ ok: true, status: 200, json: async () => ({ errors: [{ message: 'no access' }] }) });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl });
  await assert.rejects(board.setStatus(issue(1), 'Next'), /no access/);
});
