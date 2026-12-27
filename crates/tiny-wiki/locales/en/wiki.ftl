# tiny-wiki messages (English). Shared chrome lives in tiny-ui's suite.ftl.

## Navigation
nav-pages = Pages
nav-new-page = New page
crumbs-label = Breadcrumbs
crumbs-home = Wiki

## Home and lists
home-heading = Wiki
home-recent = Recently changed
home-empty = There are no pages yet. You write the first one with “New page”.
home-tree-empty = All pages will be listed here with their subpages.
home-missing = Wanted pages
home-missing-hint = Pages that are linked with [[Title]] but don't exist yet.
linked-from-count = { $count ->
    [one] linked from one page
   *[other] linked from { $count } pages
}
pages-all = All pages
table-updated = Changed
table-when = When
table-author = By
table-note = Note
table-expires = Works until
table-deleted = Deleted
template-tag = Template

## Page
page-new = New page
page-edit-heading = Edit "{ $title }"
page-meta = Changed by { $by } on { $at }
page-history = History
page-share = Share
page-shared-count = { $count ->
    [one] Shared (1 link)
   *[other] Shared ({ $count } links)
}
page-add-child = Subpage
page-delete-confirm = Move this page to the trash? Admins can restore it for 30 days. Its share links stop working.
page-empty = This page has no text yet.
page-children = Subpages
page-backlinks = Linked from
link-missing-hint = (new)
link-internal = internal link

## Editor
field-title = Title
field-parent = Under
parent-none = (top level)
field-is-template = Offer as template
field-body = Text
field-note = What changed?
field-note-placeholder = Optional, shown in the history
editor-write = Write
editor-preview = Preview
editor-help = Markdown. Link pages with [[Title]], records with [[crm:contact:12]], [[projects:task:7]] or [[orders:order:3]]; add a label with [[crm:contact:12|Jane]].
editor-unsaved = You have unsaved changes. Leave anyway?
preview-empty = Nothing to preview yet.
toolbar-heading = Heading
toolbar-bold = Bold
toolbar-list = List
toolbar-task = Checkbox
toolbar-page-link = Link to a page
toolbar-page-placeholder = Page title
toolbar-suite-link = Link to a CRM contact
template-start-from = Start from
template-blank = Blank page
template-use = Use
starter-meeting-notes = Meeting notes
starter-customer-onboarding = Customer onboarding

## Conflicts
conflict-heading = Someone else saved this page meanwhile
conflict-explained = The page was changed while you were editing. Nothing was lost: your text is still in the editor below.
conflict-how = On the left is the version now in the wiki; on the right, what your text changes compared to it. Merge what you need into the editor and save again.
conflict-current = Version in the wiki
conflict-diff = Your changes against it

## History
history-heading = History of "{ $title }"
history-revisions = Revisions
revision-current = Current
revision-show = Show
revision-restore = Restore
revision-restore-confirm = Restore this version? It is saved as a new revision; nothing is lost.
revision-restored-note = Restored revision { $id }
revision-changes = Changes in this revision
revision-first = First version
revision-no-text-change = The text did not change in this revision.
revision-text = Text of this revision

## Share links
share-heading = Share "{ $title }"
share-explained = Anyone with a share link can read this page without signing in: its latest text, nothing else. Links to CRM, projects or orders are shown as their label only, and links to other wiki pages are not clickable.
share-created = Your new link. Copy it now: it is not shown again.
share-links = Active links
share-none = No active share links.
share-no-expiry = No end date
share-expires-on = Works until (optional)
share-create = Create share link
share-revoke = Revoke
share-revoke-confirm = Revoke this link? Anyone using it loses access right away.
public-updated = Last changed on { $date }
public-footer = Shared from Tiny Wiki. This page is read-only.

## Trash
trash-heading = Trash
trash-pages = Deleted pages
trash-explained = Deleted pages stay here for { $days } days, then they are removed for good.
trash-empty = The trash is empty.
trash-restore = Restore
trash-subpage-access = A subpage has its own restriction that shares no group with this page's. Change the subpage's access or move it first.
trash-subpage-access-pages = Subpages in the way: { $pages }.
trash-blocked-title = This page was not moved to the trash.
trash-blocked-visible = These subpages have their own restriction that shares no group with this page's. Without this page they could not keep both:
trash-blocked-in-trash = in the trash
trash-blocked-todo = Move each of them to another place, or change its access so that it shares a group with this page. Then delete this page again.
trash-blocked-todo-trashed = Restore a subpage that is in the trash first, then move it or change its access.
trash-blocked-hidden = A subpage you have no access to has its own restriction that shares no group with this page's. An admin can help.
trash-blocked-hidden-too = A subpage you have no access to is in the way as well. An admin can help.

## Validation
title-too-long = The title can be at most { $max } characters.
body-too-long = The text is too long (at most { $max } bytes).
note-too-long = The note can be at most { $max } characters.
text-required = Text is required.
expires-invalid = Use a date like 2027-01-31.
parent-cycle = A page can't be placed under itself or one of its subpages.
target-invalid = Target must look like crm:contact:12.

## Rich editor (Milkdown, ADR 34)
rich-confirm = Confirm
rich-placeholder = Write, or type / for blocks and links
rich-bold = Bold
rich-italic = Italic
rich-strikethrough = Strikethrough
rich-inline-code = Inline code
rich-link = Link
rich-paragraph = Paragraph
rich-heading1 = Heading 1
rich-heading2 = Heading 2
rich-heading3 = Heading 3
rich-heading4 = Heading 4
rich-heading5 = Heading 5
rich-heading6 = Heading 6
rich-quote = Quote
rich-divider = Divider
rich-bullet-list = Bullet list
rich-ordered-list = Numbered list
rich-task-list = Task list
rich-table = Table
rich-code-block = Code block
rich-group-text = Text
rich-group-list = Lists
rich-group-advanced = More
rich-group-components = Components
rich-text = Text
rich-add-block = Add block
rich-link-placeholder = Paste a link
rich-link-copy = Copy link
rich-link-edit = Edit link
rich-link-remove = Remove link
rich-code-plain = Text
rich-table-add-row = Add row
rich-table-add-column = Add column
rich-table-delete-row = Delete row
rich-table-delete-column = Delete column
rich-table-align-left = Align left
rich-table-align-center = Center
rich-table-align-right = Align right
rich-group-suite = Links
rich-link-to = Link to a record or page
rich-picker-label = Link to
rich-picker-placeholder = Search the suite…
rich-picker-hint = ↑↓ choose · Enter link · Esc cancel
rich-picker-page-by-title = Wiki page by this title
rich-switch-plain = Edit as Markdown
rich-switch-rich = Back to the editor

## Sidebar and editing in place
sidebar-label = Page tree
sidebar-empty = No pages yet.
sidebar-toggle = Show or hide pages under "{ $title }"
sidebar-add-child = New page under "{ $title }"
inline-saving = Saving…
inline-saved = Saved
inline-unsaved = Not saved yet
inline-save-failed = Could not save. Your text is still here; it will be tried again.
inline-conflict = Someone else changed this page while you were writing. Your text is kept; open the full editor to compare and save it.
inline-open-full = Compare and save
inline-done = Done
sidebar-menu = More for "{ $title }"
sidebar-menu-label = Page options
sidebar-move-to = Move under
sidebar-move = Move
sidebar-drop-top = Drop a page here to move it to the top level

## Access (plan permissions.md, ADR 37)
access-button = Access
access-title = Who sees this page?
access-hint = Nobody ticked: everyone who can see the page above. Ticked: only these groups (and admins), for the pages below it too. Share links keep working.
access-save = Save access
access-only = Only for: { $groups }
access-inherited = Restricted by page "{ $page }": { $groups }
access-no-groups = There are no groups yet. Admins create them in the user administration.
access-no-directory = The group list can't be loaded right now (tiny-auth is not reachable or auth is off).
access-keep-own-group = Keep at least one of your own groups ticked, or you would lock yourself out.
access-group-unknown = Group { $id } does not exist.
page-parent-required = Choose the page this one goes under.

# Slash commands in the search bar (ADR 48)
command-page-new = New wiki page
command-page-new-keywords = page, wiki page, new page, write
