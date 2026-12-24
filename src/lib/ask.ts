/** Changes to workspaces, tag lists, groups and tags that ask for a name or a confirmation first. */

import { api, type Named, type Tag, type TagList } from './api'
import { app } from './app.svelte'
import { plural } from './format'

function askName(
  title: string,
  value: string,
  button: string,
  done: (name: string) => Promise<unknown>,
  text?: string
) {
  app.dialog = { kind: 'name', title, value, button, done, text }
}

export const newList = () =>
  askName('New tag list', '', 'Create', async (name) => app.openList(await api.addList(name)))

export const renameList = (list: TagList) =>
  askName('Rename tag list', list.name, 'Rename', (name) => app.editList({ do: 'rename', name }))

export function deleteList(list: TagList) {
  app.dialog = {
    kind: 'confirm',
    title: `Delete the tag list ${list.name}?`,
    text: `Its ${plural(list.tags.length, 'tag')} and groups are gone from the app. Files keep their tags.`,
    button: 'Delete',
    done: async () => {
      await api.deleteList(list.id)
      await app.openList(null)
    }
  }
}

export async function importLists() {
  try {
    const last = await api.importLists()
    if (last !== null) await app.openList(last)
  } catch (e) {
    app.fail(e)
  }
}

export const newGroup = () =>
  askName('New group', '', 'Create', (name) => app.editList({ do: 'addGroup', name }))

export const renameGroup = ({ id, name }: Named) =>
  askName('Rename group', name, 'Rename', (name) => app.editList({ do: 'renameGroup', id, name }))

export const renameTag = ({ id, name }: Tag) =>
  askName(
    'Rename tag',
    name,
    'Rename',
    (name) => app.editList({ do: 'renameTag', id, name }),
    'This changes the list. Files keep the old tag.'
  )

export const renameInFiles = (tag: string) =>
  askName(`Rename ${tag} in all files`, tag, 'Continue', (to) => app.changeTagInFiles(tag, to))

export const newWorkspace = () => askName('New workspace', '', 'Create', app.addWorkspace)

export const renameWorkspace = () =>
  askName('Rename workspace', app.workspace.name, 'Rename', (name) => app.change({ name }))

export function deleteWorkspace() {
  app.dialog = {
    kind: 'confirm',
    title: `Delete the workspace ${app.workspace.name}?`,
    text: 'Its folder and files are not touched.',
    button: 'Delete',
    done: app.deleteWorkspace
  }
}
