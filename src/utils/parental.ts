import type { AppSettings, Category } from '@/types/iptv';

const ADULT_KEYWORDS = ['+18', '18+', 'adult', 'xxx', 'erotik', 'porn', 'yetiskin', 'yetişkin'];

export function isCategoryLocked(category: Category, settings: AppSettings): boolean {
  if (!settings.parentalPin || settings.parentalPin.trim().length < 4) return false;
  if (settings.lockedCategories?.includes(category.categoryId)) return true;
  const lower = category.name.toLowerCase();
  return ADULT_KEYWORDS.some((kw) => lower.includes(kw));
}
