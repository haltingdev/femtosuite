## tiny-files (ADR 36)

nav-files = Files
crumbs-label = Folders

upload-choose = Upload files
upload-submit = Upload
upload-progress = Uploading…
upload-hint = Drop files here, or choose them with "Upload files". Up to { $max } per file.
folder-new = New folder
folder-new-label = Name of the new folder
folder-new-placeholder = Folder name
folder-empty = This folder is empty.
folder-delete = Delete folder
folder-delete-confirm = Delete this empty folder?
folder-not-empty = Only an empty folder can be deleted. Move or delete what is in it first (files in the trash count until they are removed for good).
folder-not-found = That folder does not exist (any more).
file-delete = Move "{ $name }" to the trash
file-delete-confirm = Move this file to the trash? It can be restored from there for a while.

col-size = Size
col-uploaded = Uploaded

usage-used = { $used } used
usage-of-quota = { $used } of { $quota } used

## Errors (stable codes)
name-required = Please give a name.
name-too-long = The name can be at most { $max } characters long.
name-invalid = A name cannot contain / or \ and cannot be "." or "..".
upload-too-large = The file is too large. The limit is { $max } per file.
upload-over-quota = There is not enough storage left for this upload: the limit for all files together is { $quota }. Delete files you no longer need, or ask an admin to raise the limit (setting TINY_FILES_QUOTA_GB).
upload-not-for-guests = Guests can't upload files here. Ask someone on the team to add the file for you.
upload-no-file = Please choose a file to upload.
upload-broken = The upload broke off. Please try again.
upload-failed = The file could not be stored. Please try again in a moment.

## Access (plan permissions.md, ADR 37)
shared-with-you = Shared with you
shared-nothing = Nothing has been shared with you yet.
access-button = Access
access-title = Who sees this folder?
access-hint = Nobody ticked: everyone who can see the folder above. Ticked: only these groups (and admins), for everything inside too.
access-save = Save access
access-restricted = Restricted
access-only = Only for: { $groups }
access-inherited = Restricted by folder "{ $folder }": { $groups }
access-no-groups = There are no groups yet. Admins create them in the user administration.
access-no-directory = The group list can't be loaded right now (tiny-auth is not reachable or auth is off).
access-keep-own-group = Keep at least one of your own groups ticked, or you would lock yourself out.
access-group-unknown = Group { $id } does not exist.

## Files: details, versions, trash (plan files.md step 3, ADR 45)
nav-trash = Trash
file-details = Details of "{ $name }"
file-open = Open
file-to-trash = Move to trash
file-type = Type
file-kind-pdf = PDF document
file-kind-image = { $format } image
file-kind-text = Text file
file-kind-csv = CSV table
file-kind-html = HTML page
file-kind-markdown = Markdown text
file-kind-json = JSON file
file-kind-xml = XML file
file-kind-zip = ZIP archive
file-kind-word = Word document
file-kind-excel = Excel spreadsheet
file-kind-powerpoint = PowerPoint presentation
file-kind-odt = OpenDocument text
file-kind-ods = OpenDocument spreadsheet
file-kind-audio = Audio file
file-kind-video = Video
file-kind-ext = { $format } file
file-kind-other = File
file-version = Version
versions-heading = Versions
version-choose = Upload new version
version-submit = Upload version
version-hint = A new version keeps the name; older versions stay downloadable. Up to { $max }.
version-label = v{ $number }
version-current = current
attached-heading = Attached to
attached-none = This file is not attached to any record.
attached-only-note = Uploaded to a record: it does not show in the folders, and it goes to the trash when it is taken off its last record.
trash-hint = Deleted files stay here for { $days } days, then they are removed for good.
trash-empty = The trash is empty.
trash-restore = Restore "{ $name }"
trash-purge = Delete "{ $name }" for good
trash-purge-confirm = Delete this file and all its versions for good? It cannot be restored.
col-deleted = Deleted
col-purge-on = Removed on

## Errors (stable codes), steps 2 and 3
target-invalid = "{ $target }" is not a record files can be attached to.
record-not-found = That record does not exist (any more).
record-unavailable = The app this record belongs to does not answer right now. Please try again in a moment.
file-not-found = That file does not exist (any more).
version-unchanged = This is the same content as the current version.
file-locked = This file is locked because a checked record relies on it, so it can no longer be changed, moved or deleted.
file-locked-note = This file is the original of a record that has been checked, and it is locked for that reason. You can still open it, but it can no longer be changed, moved or deleted.
file-changed = The file has been replaced since you last looked at it. Please look at it again before you go on.

## Versions: restore; picker "From documents" (ADR 45)
version-restore = Make v{ $number } current again
version-restore-confirm = Make this version current again? It becomes the newest version; nothing is lost.
pick-heading = Attach a document to
pick-back = Back to the record
pick-search = Search
pick-search-label = Search documents by name
pick-search-placeholder = File name
pick-hint-recent = The newest documents you can see. Search by name for others.
pick-hint-search = Documents whose name matches.
pick-none = No documents found.
pick-attach = Attach
pick-attach-name = Attach "{ $name }"
pick-attached = attached

## Moving files (ADR 45)
move-label = Folder
move-submit = Move
move-choose = Choose a folder
move-top-level = Top level
move-hint = Moving changes who sees the file: it follows the access of its new folder.
move-hint-attachment = Uploaded to a record: move it into a folder to keep it with the documents too.
