ALTER TABLE `posts` MODIFY COLUMN `title` varchar(200);--> statement-breakpoint
CREATE INDEX `posts_author_idx` ON `posts` (`author_id`);