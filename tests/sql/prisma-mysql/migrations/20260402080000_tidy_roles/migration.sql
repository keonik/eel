-- AlterTable
ALTER TABLE `User` MODIFY `role` ENUM('ADMIN', 'EDITOR', 'MEMBER') NOT NULL DEFAULT 'ADMIN';

-- AlterTable
ALTER TABLE `Profile` MODIFY `bio` VARCHAR(191) NOT NULL DEFAULT '';

-- CreateIndex
CREATE INDEX `Post_authorId_idx` ON `Post`(`authorId`);

