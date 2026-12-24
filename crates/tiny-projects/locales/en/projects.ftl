# tiny-projects messages (i18n plan, decision 2: locales/<lang>/<app>.ftl).
# Shared chrome (skip link, pickers, language switch, buttons, enum
# labels) comes from tiny-ui's suite.ftl.

# Navbar
nav-projects = Projects
nav-tasks = Tasks

# Shared table headers (dashboard, projects, tasks, project detail)
table-project = Project
table-priority = Priority
table-tasks = Tasks
table-crm-contact = CRM contact
table-crm-deal = CRM deal

# Dashboard
dashboard-title = Dashboard
dashboard-stat-active-projects = Active projects
dashboard-stat-overdue = Overdue
dashboard-overdue-heading = Overdue tasks
dashboard-no-overdue = Nothing overdue.

# Projects page
projects-all = All projects
projects-empty = No projects yet.
project-add = Add project

# Project detail page
project-delete-confirm = Delete this project? Tasks are kept but unlinked.

# Tasks page
tasks-filter-aria = Filter by status
tasks-filter-all = All
tasks-empty = No tasks here.
task-add = Add task
task-delete-confirm = Delete this task?

# Project form (full page + modal)
project-new-heading = New project
project-edit-heading = Edit project #{$id}
project-field-name = Name
project-field-description = Description
project-field-status = Status
project-field-customer = Customer
project-customer-none = No customer
project-field-budget = Hour budget
project-budget-help = Hours for the whole project, like 120 or 80:30. Tiny Time warns at 80 % and 100 %. Empty: no budget.
budget-invalid = The budget is a number of hours, like 120, 120,5 or 80:30.

# Task form (full page + modal)
task-new-heading = New task
task-edit-heading = Edit task #{$id}
task-field-title = Title
task-field-project = Project
task-field-status = Status
task-status-of = Status of { $title }
task-field-priority = Priority
task-field-due = Due date
task-field-notes = Notes
task-field-crm-contact = CRM contact
task-field-crm-deal = CRM deal
task-form-no-project = no project
task-form-no-crm-contact = no CRM contact
task-form-no-crm-deal = no CRM deal

# Modal chrome + back links

## Validation error codes (i18n plan step 5; ftl key == error code)
## Shared codes (name-required, title-required, status-invalid,
## due-date-invalid) live in tiny-ui's suite.ftl.
priority-invalid = Priority must be one of: { $allowed }

## Access (plan permissions.md, ADR 37)
access-button = Access
access-title = Who sees this project?
access-hint = Nobody ticked: every member. Ticked: only these groups (and admins), with all the project's tasks. Guests in these groups see the project too.
access-save = Save access
access-only = Only for: { $groups }
access-restricted = Restricted to groups
access-no-groups = There are no groups yet. Admins create them in the user administration.
access-no-directory = The group list can't be loaded right now (tiny-auth is not reachable or auth is off).
access-keep-own-group = Keep at least one of your own groups ticked, or you would lock yourself out.
access-group-unknown = Group { $id } does not exist.
project-delete-confirm-restricted = Delete this project and its tasks? Because the project is restricted, its tasks are deleted with it.
task-project-required = Choose one of the projects shared with you.
task-project-not-found = That project doesn't exist.

# Slash commands in the search bar (ADR 48)
command-task-new = New task
command-task-new-keywords = task, add task, todo
command-project-new = New project
command-project-new-keywords = project, add project
