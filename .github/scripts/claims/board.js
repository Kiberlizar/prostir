// The organisation's project board. GITHUB_TOKEN cannot reach an organisation's project,
// so the board takes its own fine-grained token (PROJECT_TOKEN, Projects read and write
// on the organisation). Without the token every board step is skipped and the rest of
// the bot still works. GraphQL is called with fetch: github-script v8 gives the script
// no way to make a second Octokit client.
//
// The option ids of the Status field are looked up by name on each run, so renaming or
// recreating an option does not silently write a stale id; a name that is missing
// stops the run with an error.

'use strict';

const { STATUS } = require('./rules.js');

const PROJECT_ID = 'PVT_kwDOFXLTvM4BvRgA';
const STATUS_FIELD_ID = 'PVTSSF_lADOFXLTvM4BvRgAzhtSVfo';

const FIELD_QUERY = `
query($field: ID!) {
  node(id: $field) {
    ... on ProjectV2SingleSelectField { name options { id name } }
  }
}`;

const ISSUE_ITEMS_QUERY = `
query($issue: ID!, $fieldName: String!) {
  node(id: $issue) {
    ... on Issue {
      projectItems(first: 50) {
        nodes {
          id
          project { id }
          fieldValueByName(name: $fieldName) {
            ... on ProjectV2ItemFieldSingleSelectValue { optionId }
          }
        }
      }
    }
  }
}`;

const PROJECT_ITEMS_QUERY = `
query($project: ID!, $after: String, $fieldName: String!) {
  node(id: $project) {
    ... on ProjectV2 {
      items(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          content { ... on Issue { id } }
          fieldValueByName(name: $fieldName) {
            ... on ProjectV2ItemFieldSingleSelectValue { optionId }
          }
        }
      }
    }
  }
}`;

const ADD_ITEM = `
mutation($project: ID!, $content: ID!) {
  addProjectV2ItemById(input: { projectId: $project, contentId: $content }) { item { id } }
}`;

const SET_STATUS = `
mutation($project: ID!, $item: ID!, $field: ID!, $option: String!) {
  updateProjectV2ItemFieldValue(
    input: { projectId: $project, itemId: $item, fieldId: $field, value: { singleSelectOptionId: $option } }
  ) { projectV2Item { id } }
}`;

function disabledBoard() {
  return {
    enabled: false,
    async setStatus() {},
    async reconcile() {},
  };
}

function makeBoard({ token, log, dryRun, fetchImpl = globalThis.fetch, url }) {
  if (!token) {
    log.notice('PROJECT_TOKEN is not set, so the project board is left as it is. Everything else still runs.');
    return disabledBoard();
  }
  const endpoint = url || process.env.GITHUB_GRAPHQL_URL || 'https://api.github.com/graphql';

  async function graphql(query, variables) {
    const response = await fetchImpl(endpoint, {
      method: 'POST',
      headers: {
        Authorization: `bearer ${token}`,
        'Content-Type': 'application/json',
        'User-Agent': 'prostir-claims',
      },
      body: JSON.stringify({ query, variables }),
    });
    const json = await response.json().catch(() => ({}));
    if (!response.ok || json.errors) {
      const detail = json.errors ? json.errors.map((e) => e.message).join('; ') : `HTTP ${response.status}`;
      throw new Error(`Project board request failed: ${detail}`);
    }
    return json.data;
  }

  let field = null;
  async function statusField() {
    if (!field) {
      const data = await graphql(FIELD_QUERY, { field: STATUS_FIELD_ID });
      const node = data && data.node;
      if (!node || !node.options) {
        throw new Error(`The Status field ${STATUS_FIELD_ID} was not found on the project board.`);
      }
      const options = new Map();
      for (const name of Object.values(STATUS)) {
        const option = node.options.find((o) => o.name === name);
        if (!option) {
          throw new Error(`The board's Status field has no option named "${name}". Rename it back or update the bot.`);
        }
        options.set(name, option.id);
      }
      field = { name: node.name, options };
    }
    return field;
  }

  async function addItem(issue) {
    const data = await graphql(ADD_ITEM, { project: PROJECT_ID, content: issue.node_id });
    return data.addProjectV2ItemById.item.id;
  }

  // Writes only when the item is missing or its Status differs.
  async function apply(issue, status, current) {
    const { options } = await statusField();
    const option = options.get(status);
    if (current && current.optionId === option) return false;
    if (dryRun) {
      log.info(`Dry run: would set #${issue.number} to ${status}${current ? '' : ' (adding it to the board)'}.`);
      return true;
    }
    const itemId = current ? current.itemId : await addItem(issue);
    await graphql(SET_STATUS, { project: PROJECT_ID, item: itemId, field: STATUS_FIELD_ID, option });
    log.info(`Set #${issue.number} to ${status}.`);
    return true;
  }

  function current(node) {
    return { itemId: node.id, optionId: node.fieldValueByName ? node.fieldValueByName.optionId : null };
  }

  return {
    enabled: true,

    // One issue, after an event. `issue` is the REST issue (number and node_id).
    async setStatus(issue, status) {
      const { name } = await statusField();
      const data = await graphql(ISSUE_ITEMS_QUERY, { issue: issue.node_id, fieldName: name });
      const items = (data.node && data.node.projectItems && data.node.projectItems.nodes) || [];
      const item = items.find((node) => node.project && node.project.id === PROJECT_ID);
      await apply(issue, status, item ? current(item) : null);
    },

    // The daily pass: every open issue on the board, with the status the rule gives.
    // `wanted` is a list of { issue, status }.
    async reconcile(wanted) {
      const { name } = await statusField();
      const byContent = new Map();
      let after = null;
      for (;;) {
        const data = await graphql(PROJECT_ITEMS_QUERY, { project: PROJECT_ID, after, fieldName: name });
        const items = data.node.items;
        for (const node of items.nodes) {
          if (node.content && node.content.id) byContent.set(node.content.id, current(node));
        }
        if (!items.pageInfo.hasNextPage) break;
        after = items.pageInfo.endCursor;
      }
      let changed = 0;
      for (const { issue, status } of wanted) {
        if (await apply(issue, status, byContent.get(issue.node_id) || null)) changed += 1;
      }
      log.info(`Board: ${wanted.length} open issues checked, ${changed} ${dryRun ? 'would change' : 'changed'}.`);
    },
  };
}

module.exports = { makeBoard, PROJECT_ID, STATUS_FIELD_ID };
