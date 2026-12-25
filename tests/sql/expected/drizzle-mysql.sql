Reading schema files:
/private/tmp/eel-mig/drizzle/schemas/mysql/4.ts

CREATE TABLE `authors` (
	`id` int AUTO_INCREMENT NOT NULL,
	`email` varchar(255) NOT NULL,
	`name` text,
	`mentor_id` int,
	CONSTRAINT `authors_id` PRIMARY KEY(`id`),
	CONSTRAINT `authors_email_unique` UNIQUE(`email`)
);

CREATE TABLE `post_tags` (
	`post_id` int NOT NULL,
	`tag_id` int NOT NULL,
	CONSTRAINT `post_tags_post_id_tag_id_pk` PRIMARY KEY(`post_id`,`tag_id`)
);

CREATE TABLE `posts` (
	`id` int AUTO_INCREMENT NOT NULL,
	`author_id` int NOT NULL,
	`title` varchar(200),
	`status` enum('draft','published','archived') NOT NULL DEFAULT 'draft',
	CONSTRAINT `posts_id` PRIMARY KEY(`id`)
);

CREATE TABLE `profiles` (
	`id` int AUTO_INCREMENT NOT NULL,
	`author_id` int NOT NULL,
	`bio` text,
	CONSTRAINT `profiles_id` PRIMARY KEY(`id`),
	CONSTRAINT `profiles_author_idx` UNIQUE(`author_id`)
);

CREATE TABLE `tags` (
	`id` int AUTO_INCREMENT NOT NULL,
	`label` text NOT NULL,
	CONSTRAINT `tags_id` PRIMARY KEY(`id`),
	CONSTRAINT `tags_label_unique` UNIQUE(`label`)
);

ALTER TABLE `authors` ADD CONSTRAINT `authors_mentor_id_authors_id_fk` FOREIGN KEY (`mentor_id`) REFERENCES `authors`(`id`) ON DELETE no action ON UPDATE no action;
ALTER TABLE `post_tags` ADD CONSTRAINT `post_tags_post_id_posts_id_fk` FOREIGN KEY (`post_id`) REFERENCES `posts`(`id`) ON DELETE no action ON UPDATE no action;
ALTER TABLE `post_tags` ADD CONSTRAINT `post_tags_tag_id_tags_id_fk` FOREIGN KEY (`tag_id`) REFERENCES `tags`(`id`) ON DELETE no action ON UPDATE no action;
ALTER TABLE `posts` ADD CONSTRAINT `posts_author_id_authors_id_fk` FOREIGN KEY (`author_id`) REFERENCES `authors`(`id`) ON DELETE cascade ON UPDATE no action;
ALTER TABLE `profiles` ADD CONSTRAINT `profiles_author_id_authors_id_fk` FOREIGN KEY (`author_id`) REFERENCES `authors`(`id`) ON DELETE no action ON UPDATE no action;
CREATE INDEX `posts_author_idx` ON `posts` (`author_id`);
