CREATE TABLE `post_tags` (
	`post_id` int NOT NULL,
	`tag_id` int NOT NULL,
	CONSTRAINT `post_tags_post_id_tag_id_pk` PRIMARY KEY(`post_id`,`tag_id`)
);
--> statement-breakpoint
CREATE TABLE `tags` (
	`id` int AUTO_INCREMENT NOT NULL,
	`label` text NOT NULL,
	CONSTRAINT `tags_id` PRIMARY KEY(`id`),
	CONSTRAINT `tags_label_unique` UNIQUE(`label`)
);
--> statement-breakpoint
ALTER TABLE `authors` ADD `mentor_id` int;--> statement-breakpoint
ALTER TABLE `profiles` ADD CONSTRAINT `profiles_author_idx` UNIQUE(`author_id`);--> statement-breakpoint
ALTER TABLE `post_tags` ADD CONSTRAINT `post_tags_post_id_posts_id_fk` FOREIGN KEY (`post_id`) REFERENCES `posts`(`id`) ON DELETE no action ON UPDATE no action;--> statement-breakpoint
ALTER TABLE `post_tags` ADD CONSTRAINT `post_tags_tag_id_tags_id_fk` FOREIGN KEY (`tag_id`) REFERENCES `tags`(`id`) ON DELETE no action ON UPDATE no action;--> statement-breakpoint
ALTER TABLE `authors` ADD CONSTRAINT `authors_mentor_id_authors_id_fk` FOREIGN KEY (`mentor_id`) REFERENCES `authors`(`id`) ON DELETE no action ON UPDATE no action;