DROP TABLE `drafts`;--> statement-breakpoint
ALTER TABLE `posts` MODIFY COLUMN `status` enum('draft','published','archived') NOT NULL DEFAULT 'draft';--> statement-breakpoint
ALTER TABLE `posts` DROP COLUMN `legacy`;