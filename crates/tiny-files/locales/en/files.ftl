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
folder-delete-confirm = Move this folder and everything in it to the trash? It can be restored from there for a while.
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
trash-hint = Deleted files and folders stay here for { $days } days, then they are removed for good.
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

## Unique names, renaming, moving folders (ADR 80)
quoted-name = "{ $name }"
name-taken = The name "{ $name }" is already in use in that folder, where every file and folder needs a name of its own regardless of upper and lower case. Please use another name.
folder-into-itself = A folder cannot be moved into itself or into one of the folders it contains.
upload-numbered = { $count ->
    [one] This folder already contained something with the name of your upload, so your file was stored as { $names } and nothing was replaced.
   *[other] This folder already contained the names of { $count } of your uploads, so they were stored as { $names }{ $more ->
        [0] {""}
       *[other] {" "}and { $more } more
    }, and nothing was replaced.
} If you meant to replace a file, open its details and upload a new version there.
restore-numbered = The old name was taken by another file or folder in the meantime, so this file was restored as "{ $name }".
place-button = Rename or move
rename-label = Name
rename-submit = Rename
move-folder-label = Inside the folder
move-folder-hint = Everything in the folder moves along. The folders above it also decide who sees it, so that can change with the new place.

## Folders in the trash, modification time (ADR 81)
folder-delete-name = Move the folder "{ $name }" to the trash
folder-holds-hidden = This folder contains another one that you are not allowed to see, so you cannot delete it. An admin or someone with access to everything in it can.
restore-folder-first = The folder this belongs in is in the trash as well. Please restore that folder first.
restore-folder-numbered = The old name was taken by another file or folder in the meantime, so this folder was restored as "{ $name }".
trash-folder-files = { $count ->
    [0] no files
    [one] with { $count } file
   *[other] with { $count } files
}
trash-purge-folder-confirm = Delete this folder for good, together with all files and subfolders in it? They cannot be restored.
file-modified = Last changed
modified-invalid = The upload names a time of the last change that cannot be read.

## Page "Sync with your computer" (ADR 84). Names in quotes are DriveCraft's own.
sync-title = Sync with your computer
sync-intro = You can keep a folder on your computer that holds your files from tiny files. What you change there is carried over here and the other way round, and you can also work while you are offline.
sync-app = The syncing is done by DriveCraft, a free open source app that is developed independently of tiny files. You install it once on each computer that should have the folder.
sync-untested = So far we have only tried DriveCraft with tiny files on a Mac, and nobody has tested it on Windows or Linux yet. If you use one of these, please begin with a folder whose files you also keep somewhere else.
sync-install-title = Install DriveCraft
sync-install = The download page of the project lists the files for every system under “Assets”. On a Mac you need the file that ends in .dmg, with “aarch64” in its name for Apple chips or “x86_64” for Intel, and on Windows the one that ends in setup.exe, which is “x64” for most computers.
sync-download = Open the download page
sync-windows-warning = The Windows version is not signed yet, so Windows may show a warning when you start it for the first time. If you downloaded the file from the page linked here, you can continue with “More info” and “Run anyway”, and on a computer that your organisation manages it is better to ask the person who looks after it first.
sync-account-title = Add an account
sync-account = Start DriveCraft, click “Add account” and choose “Nextcloud” from the list. tiny files is not a Nextcloud server, but it understands the same requests, which is why DriveCraft can connect to it this way.
sync-address-title = Enter the address
sync-address = DriveCraft asks for the server address. Copy the following address into the field and click “Sign in”.
sync-copy = Copy
sync-copy-label = Copy the server address
sync-copied = Copied
sync-allow-title = Allow the connection
sync-allow = Your browser opens a page that asks whether DriveCraft may connect. Give the device a name you will recognise later and allow it, and DriveCraft continues by itself. It gets a password of its own, which works for your files only and not for the other apps.
sync-folders-title = Choose your folders
sync-folders = DriveCraft then shows the folders you can see in tiny files. Turn off the ones you do not need on this computer and click “Start sync”, because nothing is downloaded before that.
sync-later-title = Once it is running
sync-later-changes = When you save a file on your computer, tiny files keeps the earlier content as an older version. Files you delete there go to the trash here and can be restored for { $days } days, while files that are deleted here also disappear from the folder on your computer.
sync-later-conflict = If a file was changed on your computer and in tiny files at the same time, DriveCraft keeps both versions and lets you decide which one stays.
sync-later-stopped = If DriveCraft only reports that the sync was stopped, its access may have been removed. Click “Sign in again” in DriveCraft and allow the connection once more, and the changes you made in the meantime will follow.
sync-later-devices = Every connected computer appears in your settings, where you can take away its access if you no longer use it or have lost it. The files that were already copied stay on that computer.
sync-devices = Show my devices
