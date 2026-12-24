import { FeedSources } from '../settings'
import { LearningPage } from '../learning'
import { QueuePage } from '../queue'
import { Daily } from './Daily'
import { PageBoundary, SearchPage } from './pages'
import { SearchHeading, SearchBar, useSearchNav } from './SearchNav'

export function SearchWorkspace() {
  const { view } = useSearchNav()
  const catalog = !['daily', 'plan', 'queue', 'saved', 'feeds'].includes(view)
  return (
    <div className="find-workspace">
      <SearchHeading />
      <PageBoundary key={catalog ? 'catalog' : view} title="搜索内容">
        {view === 'daily' || view === 'plan' ? (
          <Daily />
        ) : view === 'saved' ? (
          <LearningPage />
        ) : view === 'queue' ? (
          <QueuePage />
        ) : view === 'feeds' ? (
          <>
            <SearchBar />
            <FeedSources />
          </>
        ) : (
          <SearchPage />
        )}
      </PageBoundary>
    </div>
  )
}
