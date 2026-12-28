<script module lang="ts">
  import warning from '@tabler/icons/outline/alert-triangle.svg?raw'
  import busy from '@tabler/icons/outline/loader-2.svg?raw'
  import download from '@tabler/icons/outline/download.svg?raw'
  import back from '@tabler/icons/outline/arrow-back-up.svg?raw'
  import moved from '@tabler/icons/outline/arrow-right.svg?raw'
  import bolt from '@tabler/icons/outline/bolt.svg?raw'
  import bookmark from '@tabler/icons/outline/bookmark.svg?raw'
  import check from '@tabler/icons/outline/check.svg?raw'
  import copy from '@tabler/icons/outline/copy.svg?raw'
  import duplicate from '@tabler/icons/outline/copy-plus.svg?raw'
  import save from '@tabler/icons/outline/device-floppy.svg?raw'
  import down from '@tabler/icons/outline/chevron-down.svg?raw'
  import left from '@tabler/icons/outline/chevron-left.svg?raw'
  import right from '@tabler/icons/outline/chevron-right.svg?raw'
  import up from '@tabler/icons/outline/chevron-up.svg?raw'
  import more from '@tabler/icons/outline/dots.svg?raw'
  import shown from '@tabler/icons/outline/eye.svg?raw'
  import hidden from '@tabler/icons/outline/eye-off.svg?raw'
  import document from '@tabler/icons/outline/file-text.svg?raw'
  import files from '@tabler/icons/outline/files.svg?raw'
  import imported from '@tabler/icons/outline/file-import.svg?raw'
  import other from '@tabler/icons/outline/file.svg?raw'
  import exported from '@tabler/icons/outline/file-export.svg?raw'
  import filter from '@tabler/icons/outline/filter-2.svg?raw'
  import folder from '@tabler/icons/outline/folder.svg?raw'
  import folders from '@tabler/icons/outline/folders.svg?raw'
  import text from '@tabler/icons/outline/forms.svg?raw'
  import select from '@tabler/icons/outline/list-check.svg?raw'
  import grid from '@tabler/icons/outline/layout-grid.svg?raw'
  import sidebar from '@tabler/icons/outline/layout-sidebar.svg?raw'
  import unlock from '@tabler/icons/outline/lock-open.svg?raw'
  import lock from '@tabler/icons/outline/lock.svg?raw'
  import minus from '@tabler/icons/outline/minus.svg?raw'
  import audio from '@tabler/icons/outline/music.svg?raw'
  import project from '@tabler/icons/outline/palette.svg?raw'
  import edit from '@tabler/icons/outline/pencil.svg?raw'
  import image from '@tabler/icons/outline/photo.svg?raw'
  import media from '@tabler/icons/outline/photo-video.svg?raw'
  import maximize from '@tabler/icons/outline/square.svg?raw'
  import pause from '@tabler/icons/outline/player-pause.svg?raw'
  import play from '@tabler/icons/outline/player-play.svg?raw'
  import plus from '@tabler/icons/outline/plus.svg?raw'
  import loop from '@tabler/icons/outline/repeat.svg?raw'
  import restore from '@tabler/icons/outline/squares.svg?raw'
  import refresh from '@tabler/icons/outline/refresh.svg?raw'
  import sort from '@tabler/icons/outline/arrows-sort.svg?raw'
  import search from '@tabler/icons/outline/search.svg?raw'
  import single from '@tabler/icons/outline/rectangle.svg?raw'
  import settings from '@tabler/icons/outline/settings.svg?raw'
  import layers from '@tabler/icons/outline/stack-2.svg?raw'
  import tags from '@tabler/icons/outline/tags.svg?raw'
  import trash from '@tabler/icons/outline/trash.svg?raw'
  import video from '@tabler/icons/outline/video.svg?raw'
  import muted from '@tabler/icons/outline/volume-off.svg?raw'
  import volume from '@tabler/icons/outline/volume.svg?raw'
  import open from '@tabler/icons/outline/external-link.svg?raw'
  import close from '@tabler/icons/outline/x.svg?raw'
  import bookmarked from '@tabler/icons/filled/bookmark.svg?raw'

  const icons = {
    sort,
    audio,
    back,
    bolt,
    bookmark,
    bookmarked,
    busy,
    check,
    close,
    copy,
    document,
    down,
    download,
    duplicate,
    edit,
    export: exported,
    files,
    filter,
    folder,
    folders,
    grid,
    hidden,
    image,
    import: imported,
    layers,
    left,
    lock,
    loop,
    maximize,
    media,
    minus,
    more,
    moved,
    muted,
    open,
    other,
    pause,
    play,
    plus,
    project,
    refresh,
    restore,
    right,
    save,
    search,
    select,
    settings,
    shown,
    sidebar,
    single,
    tags,
    text,
    trash,
    unlock,
    up,
    video,
    volume,
    warning
  }
  export type IconName = keyof typeof icons
</script>

<script lang="ts">
  const { name, size = 16, weight = 1.75 }: { name: IconName; size?: number; weight?: number } = $props()
</script>

<!-- The SVGs come from the icon package at build time, never from outside. -->
<span class="icon" style:--size="{size}px" style:--weight={weight} aria-hidden="true">
  {@html icons[name]}
</span>

<style>
  .icon {
    display: inline-grid;
    flex: none;
  }
  .icon :global(svg) {
    width: var(--size);
    height: var(--size);
    stroke-width: var(--weight);
  }
</style>
